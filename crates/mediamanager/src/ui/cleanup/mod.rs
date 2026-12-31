//! What deleted videos leave behind, to be picked for the trash. It looks only when asked to, and picks nothing itself.

mod list;

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::base::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, ScrollStrategy, SharedString, Styled as _, Subscription, Task, UniformListScrollHandle,
    Window, div, px,
};
use mm_app::{Files, Leftover, Leftovers, Look};
use mm_domain::ids::{JobId, LibraryId};
use mm_domain::library::{Library, LibraryKind};

use crate::app::actions::{MoveDown, MoveLeft, MoveRight, MoveUp, ToggleSelected};
use crate::app::backend::{self, Backend, error_text, has_ended};
use crate::app::commands;
use crate::app::i18n::{number, size, t, tr};
use crate::app::library_data::LibraryData;
use crate::ui::confirm::{Question, choose};
use crate::ui::shell::Page;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton, focus_ring};
use crate::ui::widgets::{crumb, empty};
pub use list::tick;
use list::{Row, rows};

const PADDING: f32 = 20.;

pub fn page(_: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(CleanUpPage::new);
    Page::new(&view, cx)
}

struct CleanUpPage {
    /// Libraries that are not looked through.
    left_out: HashSet<LibraryId>,
    phase: Phase,
    /// Moves entries to the trash. They stay on the list until it has ended.
    job: Option<JobId>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    refreshing: Task<()>,
    _data: Subscription,
}

enum Phase {
    Start,
    Looking(Looking),
    Failed(SharedString),
    Found(Found),
}

struct Looking {
    look: Look,
    _tasks: [Task<()>; 2],
}

/// Nobody waits for it when the page is gone.
impl Drop for Looking {
    fn drop(&mut self) {
        self.look.cancel();
    }
}

struct Found {
    entries: Vec<Entry>,
    rows: Vec<Row>,
    away: Vec<PathBuf>,
    incomplete: Vec<PathBuf>,
    /// The row that the keyboard is at.
    cursor: Option<usize>,
}

struct Entry {
    leftover: Leftover,
    is_picked: bool,
    /// What is in the folder is shown below it.
    is_open: bool,
}

impl Found {
    fn new(Leftovers { found, away, incomplete }: Leftovers) -> Self {
        let entries = found.into_iter().map(|leftover| Entry { leftover, is_picked: false, is_open: false }).collect();
        let mut found = Self { entries, rows: Vec::new(), away, incomplete, cursor: None };
        found.rows = rows(&found.entries);
        found
    }

    fn picked(&self) -> impl Iterator<Item = &Leftover> {
        self.entries.iter().filter(|entry| entry.is_picked).map(|entry| &entry.leftover)
    }

    /// The entry of a row, or all of a section.
    fn toggle(&mut self, row: usize) {
        self.cursor = Some(row);
        let entries = match self.rows.get(row) {
            Some(Row::Section(_, range)) => &mut self.entries[range.clone()],
            Some(Row::Entry(index)) => std::slice::from_mut(&mut self.entries[*index]),
            Some(Row::Content(..)) | None => return,
        };
        let is_picked = !entries.iter().all(|entry| entry.is_picked);
        for entry in entries {
            entry.is_picked = is_picked;
        }
    }

    /// Shows what is in the folder of a row, or hides it.
    fn open(&mut self, row: usize, is_open: bool) {
        let Some(Row::Entry(index) | Row::Content(index, _)) = self.rows.get(row) else { return };
        let index = *index;
        self.entries[index].is_open = is_open;
        self.rows = rows(&self.entries);
        self.cursor = self.rows.iter().position(|row| matches!(row, Row::Entry(entry) if *entry == index));
    }

    /// Without those that are gone.
    fn keep(&mut self, remaining: &[Leftover]) {
        let remaining: HashSet<_> = remaining.iter().map(|leftover| (leftover.root, &leftover.path)).collect();
        self.entries.retain(|entry| remaining.contains(&(entry.leftover.root, &entry.leftover.path)));
        self.rows = rows(&self.entries);
        self.cursor = None;
    }
}

impl CleanUpPage {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            left_out: HashSet::new(),
            phase: Phase::Start,
            job: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            refreshing: Task::ready(()),
            _data: cx.observe_global::<LibraryData>(Self::update),
        }
    }

    fn update(&mut self, cx: &mut Context<Self>) {
        let jobs = LibraryData::global(cx).jobs();
        if self.job.is_some_and(|id| jobs.iter().any(|job| job.progress.id == id && has_ended(job))) {
            self.job = None;
            self.refresh(cx);
        }
        cx.notify();
    }

    /// Takes what is gone off the list.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let Phase::Found(found) = &self.phase else { return };
        let leftovers = found.entries.iter().map(|entry| entry.leftover.clone()).collect();
        let remaining = backend::remaining_leftovers(leftovers, cx);
        self.refreshing = cx.spawn(async move |page, cx| {
            let remaining = remaining.await;
            let _ = page.update(cx, |page, cx| {
                match (&mut page.phase, remaining) {
                    (Phase::Found(found), Ok(remaining)) => found.keep(&remaining),
                    (_, Ok(_)) => {}
                    (_, Err(error)) => page.phase = Phase::Failed(error_text(&error).into()),
                }
                cx.notify();
            });
        });
    }

    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = libraries(cx).filter(|library| !self.left_out.contains(&library.id));
        let chosen = chosen.map(|library| library.id).collect();
        let look = Look::default();
        let finding = backend::find_leftovers(chosen, look.clone(), cx);
        let finding = cx.spawn(async move |page, cx| {
            let found = finding.await;
            let _ = page.update(cx, |page, cx| {
                page.phase = match found {
                    Ok(Some(found)) => Phase::Found(Found::new(found)),
                    Ok(None) => Phase::Start,
                    Err(error) => Phase::Failed(error_text(&error).into()),
                };
                cx.notify();
            });
        });
        let counting = cx.spawn(async move |page, cx| {
            while page.update(cx, |_, cx| cx.notify()).is_ok() {
                cx.background_executor().timer(Duration::from_millis(200)).await;
            }
        });
        // An answer for the entries before is of no use any more.
        self.refreshing = Task::ready(());
        self.phase = Phase::Looking(Looking { look, _tasks: [finding, counting] });
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn toggle(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Phase::Found(found) = &mut self.phase {
            found.toggle(row);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn step(&mut self, is_down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Found(found) = &mut self.phase else { return };
        let last = found.rows.len().saturating_sub(1);
        let cursor = match found.cursor {
            Some(cursor) if is_down => (cursor + 1).min(last),
            Some(cursor) => cursor.saturating_sub(1),
            None => 0,
        };
        found.cursor = Some(cursor);
        self.scroll.scroll_to_item(cursor, ScrollStrategy::Nearest);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn open(&mut self, row: usize, is_open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Phase::Found(found) = &mut self.phase {
            found.open(row, is_open);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn open_at_cursor(&mut self, is_open: bool, window: &mut Window, cx: &mut Context<Self>) {
        let cursor = if let Phase::Found(found) = &self.phase { found.cursor } else { None };
        match cursor {
            Some(cursor) => self.open(cursor, is_open, window, cx),
            None => cx.propagate(),
        }
    }

    fn toggle_at_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cursor = if let Phase::Found(found) = &self.phase { found.cursor } else { None };
        match cursor {
            Some(cursor) if self.focus.is_focused(window) => self.toggle(cursor, window, cx),
            // The space is for the button that has the focus.
            _ => cx.propagate(),
        }
    }

    /// Asks first, always.
    fn clean_up(&self, window: &Window, cx: &mut Context<Self>) {
        let (Phase::Found(found), Some(app)) = (&self.phase, Backend::app(cx)) else { return };
        let picked: Vec<Leftover> = found.picked().cloned().collect();
        let title = match &picked[..] {
            [] => return,
            [one] => tr("cleanup.ask_one", &[("name", &one.path.display())]),
            many => tr("cleanup.ask", &[("n", &number(many.len()))]),
        };
        let question = Question::new(title)
            .about(t("cleanup.ask_text"))
            .button(t("movie.trash"))
            .always()
            .dangerous()
            .of(picked.len());
        let (previewed, looking) = (picked.clone(), app.clone());
        let look = move |files, cx: &mut App| match files {
            Files::Preview(preview) => cx.background_spawn(looking.preview_cleanup(previewed.clone(), preview)),
            _ => Task::ready(Ok(())),
        };
        let page = cx.entity().downgrade();
        // The job compares with what was shown by itself.
        let start = move |_: Files, _: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                page.job = Some(app.start_cleanup(picked));
                if let Phase::Found(found) = &mut page.phase {
                    found.entries.iter_mut().for_each(|entry| entry.is_picked = false);
                }
                cx.notify();
            });
        };
        commands::after(choose(question, look, window, cx), start, window, cx);
    }

    /// What to look through, and the button for it.
    fn choice(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let shown: Vec<Library> = libraries(cx).cloned().collect();
        let is_none = shown.iter().all(|library| self.left_out.contains(&library.id));
        let is_looking = matches!(self.phase, Phase::Looking(_));
        let chips = shown.into_iter().map(|library| {
            let id = library.id;
            let is_in = !self.left_out.contains(&id);
            let color = theme.library_color(&library.color);
            Button::new(("library", id.0.unsigned_abs()))
                .debug_selector(move || format!("look-in-{}", id.0))
                .accessibility_label(library.name.clone())
                .selected(is_in)
                .disabled(is_looking)
                .gap(px(8.))
                .rounded(theme.radius_control.min(px(4.)))
                .focus_visible(|style| style.shadow(focus_ring(&theme)))
                .on_click(cx.listener(move |page, _, _, cx| {
                    if !page.left_out.remove(&id) {
                        page.left_out.insert(id);
                    }
                    cx.notify();
                }))
                .child(tick(Some(is_in), cx))
                .child(div().size(px(8.)).flex_none().rounded_full().bg(color))
                .child(library.name)
        });
        let chips: Vec<_> = chips.collect();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .px(px(PADDING))
            .pb(px(12.))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(16.))
                    .gap_y(px(6.))
                    .child(div().text_color(theme.colors.text_muted).child(t("cleanup.libraries")))
                    .children(chips),
            )
            .child(
                PushButton::new("look", t("cleanup.look"))
                    .with_icon("search")
                    .map(|button| if matches!(self.phase, Phase::Found(_)) { button } else { button.primary() })
                    .disabled(is_none || is_looking || self.job.is_some())
                    .on_click(cx.listener(|page, _, window, cx| page.look(window, cx))),
            )
    }

    fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.phase {
            Phase::Start => empty(t("cleanup.start"), t("cleanup.start_text"), false, vec![], cx).into_any_element(),
            Phase::Looking(Looking { look, .. }) => {
                let cancel =
                    PushButton::new("cancel-look", t("common.cancel")).on_click(cx.listener(|page, _, window, cx| {
                        page.phase = Phase::Start;
                        window.focus(&page.focus, cx);
                        cx.notify();
                    }));
                let text = tr("cleanup.folders", &[("n", &number(look.folders()))]);
                empty(t("cleanup.looking"), &text, false, vec![cancel.into_any_element()], cx).into_any_element()
            }
            Phase::Failed(text) => empty(t("cleanup.failed"), text, false, vec![], cx).into_any_element(),
            Phase::Found(found) => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .children(warning("leftovers-away", "cleanup.away", &found.away, cx))
                .children(warning("leftovers-incomplete", "cleanup.incomplete", &found.incomplete, cx))
                .map(|body| {
                    if found.entries.is_empty() {
                        body.child(empty(t("cleanup.none"), t("cleanup.none_text"), false, vec![], cx))
                    } else {
                        body.child(self.list(found, cx)).child(self.footer(found, cx))
                    }
                })
                .into_any_element(),
        }
    }

    fn footer(&self, found: &Found, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let (count, bytes) = found.picked().fold((0, 0), |(count, bytes), one| (count + 1, bytes + one.size));
        let text = match count {
            0 => t("cleanup.pick").to_owned(),
            _ => tr("cleanup.picked", &[("n", &number(count)), ("size", &size(bytes))]),
        };
        let obstacle = commands::locked(cx).or(self.job.map(|_| t("cleanup.running")));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .px(px(PADDING))
            .py(px(10.))
            .border_t_1()
            .border_color(theme.colors.line)
            .child(div().debug_selector(move || format!("picked-{count}")).flex_1().child(text))
            .child(
                PushButton::new("clean-up", t("movie.trash"))
                    .with_icon("trash")
                    .danger()
                    .disabled(count == 0)
                    .hint(obstacle)
                    .on_click(cx.listener(|page, _, window, cx| page.clean_up(window, cx))),
            )
    }
}

/// Says why nothing of some library folders is listed.
fn warning(name: &'static str, text: &'static str, folders: &[PathBuf], cx: &App) -> Option<impl IntoElement + use<>> {
    let names: Vec<String> = folders.iter().map(|folder| folder.display().to_string()).collect();
    let line =
        div().debug_selector(|| name.into()).flex_none().px(px(PADDING)).pb(px(10.)).text_color(theme(cx).colors.warn);
    (!folders.is_empty()).then(|| line.child(tr(text, &[("folders", &names.join(", "))])))
}

/// Those that can be looked through.
fn libraries(cx: &App) -> impl Iterator<Item = &Library> {
    LibraryData::global(cx).libraries().iter().filter(|library| library.kind != LibraryKind::Music)
}

impl Focusable for CleanUpPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for CleanUpPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_libraries = libraries(cx).next().is_some();
        div()
            .focus_area("cleanup-page", t("cleanup.start"), &self.focus)
            .on_action(cx.listener(|page, _: &MoveDown, window, cx| page.step(true, window, cx)))
            .on_action(cx.listener(|page, _: &MoveUp, window, cx| page.step(false, window, cx)))
            .on_action(cx.listener(|page, _: &MoveRight, window, cx| page.open_at_cursor(true, window, cx)))
            .on_action(cx.listener(|page, _: &MoveLeft, window, cx| page.open_at_cursor(false, window, cx)))
            .on_action(cx.listener(|page, _: &ToggleSelected, window, cx| page.toggle_at_cursor(window, cx)))
            .size_full()
            .flex()
            .flex_col()
            .child(crumb(t("common.back")))
            .map(|page| {
                if has_libraries {
                    page.child(self.choice(cx)).child(self.body(cx))
                } else {
                    page.child(empty(t("cleanup.no_library"), t("cleanup.no_library_text"), false, vec![], cx))
                }
            })
    }
}
