//! One set: its movies in their order. Every change is saved at once and can be taken back.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    Task, Window, div, px, relative,
};
use mm_domain::ids::{ItemRef, LibraryId, MovieId, MovieSetId};
use mm_domain::movies::{ListedMovie, MovieSet};

use super::slots::{Slot, hole_with_state, missing_count, missing_text, slots};
use super::{Movies, color, count_text};
use crate::app::actions::{Back, EditTitle, Go};
use crate::app::backend::{self, code_text, error_text};
use crate::app::commands;
use crate::app::i18n::{t, tr};
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::title::Title;
use crate::ui::RAIL_WIDTH;
use crate::ui::confirm::{Question, ask};
use crate::ui::shell::Page;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton, on_demand};
use crate::ui::widgets::shelf::{Standing, board, cover};
use crate::ui::widgets::{copyable, crumb, empty, toast_problem, toast_with_undo};

const COVER_WIDTH: f32 = 132.;
const GAP: f32 = 20.;
/// Between the edge of a board and its first cover.
const INSET: f32 = 12.;
/// Space around the page, with the insets.
const SIDE: f32 = 32. + INSET;

pub fn page(library: LibraryId, id: MovieSetId, window: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(|cx| SetPage::new(library, id, window, cx));
    Page::new(&view, cx)
}

pub(super) struct SetPage {
    pub(super) library: LibraryId,
    id: MovieSetId,
    pub(super) movies: Movies,
    /// All of them: a movie that is added leaves its old one.
    pub(super) sets: Vec<MovieSet>,
    /// What the provider knows of this one, also the movies nobody owns.
    list: Vec<ListedMovie>,
    problem: Option<SharedString>,
    pub(super) search: Entity<InputState>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    loading: Task<()>,
    /// Runs while a change is being saved; one that follows meanwhile is saved after it.
    saving: Option<Task<()>>,
    changed_again: bool,
    /// The set before the first change that is not saved yet.
    basis: Option<MovieSet>,
    /// What to say once the change is saved, with the movies that were in the set before.
    taken_out: Option<(String, Vec<MovieId>)>,
    _subscriptions: [Subscription; 3],
}

impl SetPage {
    fn new(library: LibraryId, id: MovieSetId, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("sets.search")));
        let subscriptions = [
            cx.observe_global::<LibraryData>(|page, cx| {
                if page.movies.update(page.library, cx) {
                    page.load(cx);
                }
                cx.notify();
            }),
            cx.on_focus(&focus, window, |page, _, cx| page.load(cx)),
            cx.subscribe_in(&search, window, |page, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => page.add_first(window, cx),
                _ => cx.notify(),
            }),
        ];
        let mut page = Self {
            library,
            id,
            movies: Movies::default(),
            sets: Vec::new(),
            list: Vec::new(),
            problem: None,
            search,
            focus,
            scroll: ScrollHandle::new(),
            loading: Task::ready(()),
            saving: None,
            changed_again: false,
            basis: None,
            taken_out: None,
            _subscriptions: subscriptions,
        };
        page.movies.update(library, cx);
        page.load(cx);
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        // What is shown is newer than what is stored.
        if self.saving.is_some() {
            return;
        }
        let (sets, lists) = (backend::movie_sets(cx), backend::set_lists(cx));
        self.loading = cx.spawn(async move |page, cx| {
            let loaded = async { mm_app::Result::Ok((sets.await?, lists.await?)) }.await;
            let _ = page.update(cx, |page, cx| {
                match loaded {
                    Ok((sets, mut lists)) => {
                        page.list = lists.remove(&page.id).unwrap_or_default();
                        page.problem = sets.iter().all(|set| set.id != page.id).then(|| t("error.gone").into());
                        page.sets = sets;
                    }
                    Err(error) => page.problem = Some(error_text(&error).into()),
                }
                cx.notify();
            });
        });
    }

    pub(super) fn set(&self) -> Option<&MovieSet> {
        self.sets.iter().find(|set| set.id == self.id)
    }

    /// Shows the new order at once and saves it.
    pub(super) fn change(&mut self, movies: &[MovieId], window: &mut Window, cx: &mut Context<Self>) {
        if commands::no_changes(self.library, cx).is_some() {
            return;
        }
        if self.basis.is_none() {
            self.basis = self.set().cloned();
        }
        let id = self.id;
        for set in &mut self.sets {
            if set.id == id {
                set.movies = movies.to_vec();
            } else {
                set.movies.retain(|movie| !movies.contains(movie));
            }
        }
        self.loading = Task::ready(());
        cx.notify();
        if self.saving.is_some() {
            self.changed_again = true;
        } else {
            self.save(window, cx);
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((after, before)) = self.set().cloned().zip(self.basis.take()) else { return };
        let question = Question::new(tr("confirm.save", &[("name", &after.name)])).can_keep_files();
        let changed = after.clone();
        let save = move |files, cx: &mut App| backend::save_movie_set(before.clone(), changed.clone(), files, cx);
        let saved = ask(question, save, window, cx);
        self.saving = Some(cx.spawn_in(window, async move |page, cx| {
            let saved = saved.await;
            let _ = page.update_in(cx, |page, window, cx| {
                page.saving = None;
                let taken_out = if page.changed_again { None } else { page.taken_out.take() };
                match saved {
                    Some(Ok(saved)) => {
                        if page.changed_again {
                            page.basis = Some(after);
                        }
                        if let Some(first) = saved.problems.first() {
                            let values: [(&str, &dyn std::fmt::Display); 2] =
                                [("n", &saved.problems.len()), ("cause", &code_text(first.code))];
                            toast_problem(tr("form.saved_without_files", &values), window, cx);
                        }
                        if let Some((name, before)) = taken_out.filter(|_| saved.problems.is_empty()) {
                            Self::offer_undo(&name, before, window, cx);
                        }
                        if std::mem::take(&mut page.changed_again) {
                            page.save(window, cx);
                        }
                    }
                    failed => {
                        if let Some(Err(error)) = failed {
                            toast_problem(error_text(&error), window, cx);
                        }
                        page.changed_again = false;
                        page.taken_out = None;
                        page.basis = None;
                        // Back to what is stored.
                        page.load(cx);
                    }
                }
            });
        }));
    }

    fn take_out(&mut self, movie: MovieId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(before) = self.set().map(|set| set.movies.clone()) else { return };
        let name = self.title(movie, cx).map_or_default(|title| title.name().to_owned());
        let others: Vec<MovieId> = before.iter().copied().filter(|other| *other != movie).collect();
        self.change(&others, window, cx);
        self.taken_out = self.saving.is_some().then_some((name, before));
    }

    fn offer_undo(name: &str, before: Vec<MovieId>, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.weak_entity();
        let undo = move |window: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| page.change(&before, window, cx));
        };
        toast_with_undo(tr("sets.taken_out", &[("name", &name)]), undo, window, cx);
    }

    fn shift(&mut self, index: usize, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut movies) = self.set().map(|set| set.movies.clone()) else { return };
        let places = std::iter::successors(index.checked_add_signed(by), |place| place.checked_add_signed(by));
        // Past those that are not shown.
        let shown = places.take_while(|to| *to < movies.len()).find(|to| self.title(movies[*to], cx).is_some());
        if let Some(to) = shown {
            movies.swap(index, to);
            self.change(&movies, window, cx);
        }
    }

    /// A set may hold movies of other libraries too. `None` for one that is gone.
    fn title<'a>(&'a self, movie: MovieId, cx: &'a App) -> Option<&'a Title> {
        let elsewhere = || {
            LibraryData::global(cx).find(ItemRef::Movie(movie)).map(|(_, title)| title).filter(|title| !title.is_gone())
        };
        self.movies.get(movie).or_else(elsewhere)
    }

    fn header(&self, set: &MovieSet, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let hint = commands::no_changes(self.library, cx);
        let missing = missing_text(missing_count(&self.list));
        let data = LibraryData::global(cx);
        let is_gone = |id: &&MovieId| data.find(ItemRef::Movie(**id)).is_some_and(|(_, title)| title.is_gone());
        let count = set.movies.len() - set.movies.iter().filter(is_gone).count();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(copyable(
                "copy-title",
                div()
                    .debug_selector(|| "set-name".into())
                    .font_family(theme.font_title.clone())
                    .font_weight(theme.title_weight)
                    .text_size(theme.text.h1 * theme.title_scale)
                    .line_height(relative(1.1))
                    .child(theme.title_case(&set.name)),
                set.name.clone(),
            ))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .text_color(theme.colors.text_muted)
                    .child(count_text(count))
                    .children(missing.map(|text| div().text_color(theme.colors.warn).child(text))),
            )
            .children(
                set.plot.clone().map(|plot| {
                    div().max_w(px(720.)).text_size(theme.text.lead).line_height(relative(1.55)).child(plot)
                }),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .my(px(8.))
                    .child(
                        PushButton::new("edit", t("sets.edit"))
                            .primary()
                            .with_icon("pencil")
                            .key("E")
                            .hint(commands::read_only(cx))
                            .on_click(|_, window, cx| window.dispatch_action(Box::new(EditTitle), cx)),
                    )
                    .child(
                        PushButton::new("delete", t("sets.delete"))
                            .with_icon("trash")
                            .hint(hint)
                            .on_click(cx.listener(|page, _, window, cx| page.delete(window, cx))),
                    ),
            )
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(set) = self.set() else { return };
        let question = Question::new(tr("sets.delete_ask", &[("name", &set.name)]))
            .about(t("sets.delete_text"))
            .button(t("sets.delete"))
            .can_keep_files()
            .always();
        let id = self.id;
        let removed = ask(question, move |files, cx| backend::remove_movie_set(id, files, cx), window, cx);
        cx.spawn_in(window, async move |_, cx| {
            let removed = removed.await;
            let _ = cx.update(|window, cx| match removed {
                None => {}
                Some(Ok(_)) => window.dispatch_action(Box::new(Back), cx),
                Some(Err(error)) => toast_problem(error_text(&error), window, cx),
            });
        })
        .detach();
    }

    fn shelves(&self, set: &MovieSet, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let color = color(self.library, cx);
        let can_change = commands::no_changes(self.library, cx).is_none();
        let is_shown = |id: &MovieId| self.title(*id, cx).is_some();
        let (first, last) = (set.movies.iter().position(is_shown), set.movies.iter().rposition(is_shown));
        let mut covers: Vec<AnyElement> = Vec::new();
        let room = f32::from(window.viewport_size().width) - RAIL_WIDTH - 2. * SIDE;
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a few covers")]
        let in_a_row = ((room + GAP) / (COVER_WIDTH + GAP)).max(1.) as usize;
        let year_of = |id| self.title(id, cx).and_then(Title::year);
        for slot in slots(&set.movies, &self.list, year_of) {
            let index = match slot {
                Slot::Movie(index) => index,
                Slot::Hole(hole) => {
                    covers.push(hole_with_state(hole, px(COVER_WIDTH), cx).into_any_element());
                    continue;
                }
            };
            let id = set.movies[index];
            // Its library is still loading.
            let Some(title) = self.title(id, cx).cloned() else { continue };
            let front = cover(("movie", index), &title, color, px(COVER_WIDTH), Standing::default(), window, cx)
                .focusable(true)
                .on_click(move |_, window, cx| window.dispatch_action(Box::new(Go(Route::Movie(id))), cx));
            let focus = window.use_keyed_state(("tools", index), cx, |_, cx| cx.focus_handle()).read(cx).clone();
            let group = SharedString::from(format!("set-movie-{index}"));
            let tools = on_demand(group.clone(), &focus, window, cx)
                .flex()
                .debug_selector(|| format!("set-tools-{index}"))
                .child(
                    PushButton::icon(("earlier", index), "chevron-left", t("sets.earlier"))
                        .disabled(!can_change || Some(index) == first)
                        .on_click(cx.listener(move |page, _, window, cx| page.shift(index, -1, window, cx))),
                )
                .child(
                    PushButton::icon(("take-out", index), "x", t("sets.take_out"))
                        .disabled(!can_change)
                        .on_click(cx.listener(move |page, _, window, cx| page.take_out(id, window, cx))),
                )
                .child(
                    PushButton::icon(("later", index), "chevron-right", t("sets.later"))
                        .disabled(!can_change || Some(index) == last)
                        .on_click(cx.listener(move |page, _, window, cx| page.shift(index, 1, window, cx))),
                );
            let year = title.year().map_or_else(String::new, |year| year.to_string());
            covers.push(
                div()
                    .debug_selector(|| format!("set-movie-{index}"))
                    .group(group)
                    .focus_area(("set-movie", index), title.name().to_owned(), &focus)
                    .flex()
                    .flex_col()
                    .w(px(COVER_WIDTH))
                    .child(front)
                    .child(div().mt(theme.board_height + px(8.)).truncate().child(title.name().to_owned()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(theme.text.small)
                            .text_color(theme.colors.text_muted)
                            .child(year)
                            .child(tools),
                    )
                    .into_any_element(),
            );
        }
        let mut covers = covers.into_iter();
        let rows = std::iter::from_fn(|| {
            let row: Vec<_> = covers.by_ref().take(in_a_row).collect();
            (!row.is_empty()).then_some(row)
        });
        let rows = rows.map(|row| {
            // The covers stand on it, their names are below it.
            let board = div().absolute().left_0().right_0().top(px(COVER_WIDTH * 1.5)).child(board(cx));
            div().relative().child(board).child(div().flex().gap(px(GAP)).px(px(INSET)).children(row))
        });
        let rows: Vec<_> = rows.collect();
        div().flex().flex_col().gap(px(24.)).pt(px(12.)).children(rows)
    }
}

impl Focusable for SetPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SetPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let set = self.set().cloned();
        let content = match (set, &self.problem) {
            (_, Some(text)) => empty(t("sets.not_there"), text, false, vec![], cx).into_any_element(),
            (None, None) => div().flex_1().into_any_element(),
            (Some(set), None) => div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .id("set")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .px(px(32.))
                        .pb(px(32.))
                        .child(self.header(&set, cx))
                        .child(self.shelves(&set, window, cx))
                        .child(self.add_movies(&set, window, cx)),
                )
                .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.scroll)))
                .into_any_element(),
        };
        div()
            .debug_selector(|| "set-page".into())
            .focus_area("set-page", t("shell.sets"), &self.focus)
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|page, _: &EditTitle, window, cx| {
                window.dispatch_action(Box::new(Go(Route::EditSet(page.library, page.id))), cx);
            }))
            .child(crumb(t("shell.sets")))
            .child(content)
    }
}
