//! What writing the tags of an album would change, file by file. Nothing is written before the question at its end.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, FocusHandle, Focusable, FontWeight, InteractiveElement as _,
    IntoElement, ListAlignment, ListState, ParentElement as _, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, list, px, relative,
};
use mm_app::TagWrites;
use mm_domain::ids::{AlbumId, ItemRef, LibraryId, TrackId};

use super::super::{crumb, heading};
use super::files::{file_row, refused_row};
use crate::app::actions::{Back, MoveDown, MoveUp, ToggleSelected};
use crate::app::backend::{self, Backend, error_text};
use crate::app::commands;
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::title::TitleRow;
use crate::ui::confirm::{Question, ask_plainly, bar};
use crate::ui::library::drive_notice;
use crate::ui::shell::{Page, WIDE};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton};
use crate::ui::widgets::{counter, empty};

/// `tracks`: only these.
pub fn tags_page(album: AlbumId, tracks: Option<Arc<[TrackId]>>, _: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(|cx| TagsPage::new(album, tracks, cx));
    Page::new(&view, cx)
}

struct TagsPage {
    album: AlbumId,
    phase: Phase,
    /// The head of the page, the files, then those that stay with a heading.
    list: ListState,
    focus: FocusHandle,
    _data: Subscription,
}

enum Phase {
    Reading { _reading: Reading },
    Failed(SharedString),
    Ready(Box<Found>),
}

struct Reading {
    cancel: Arc<AtomicBool>,
    _task: Task<()>,
}

/// Nobody waits for it when the page is gone.
impl Drop for Reading {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct Found {
    writes: TagWrites,
    /// One for each file.
    picked: Vec<bool>,
    /// The file that the keyboard is at.
    cursor: Option<usize>,
}

impl TagsPage {
    fn new(album: AlbumId, tracks: Option<Arc<[TrackId]>>, cx: &mut Context<Self>) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let reading = backend::preview_tags(album, tracks, Arc::clone(&cancel), cx);
        let task = cx.spawn(async move |page, cx| {
            let found = reading.await;
            let _ = page.update(cx, |page: &mut Self, cx| {
                page.phase = match found {
                    Ok(Some(writes)) => {
                        let refused = writes.refused.len();
                        page.list.reset(1 + writes.files.len() + if refused > 0 { refused + 1 } else { 0 });
                        let picked = vec![true; writes.files.len()];
                        Phase::Ready(Box::new(Found { writes, picked, cursor: None }))
                    }
                    Ok(None) => return,
                    Err(error) => Phase::Failed(error_text(&error).into()),
                };
                cx.notify();
            });
        });
        Self {
            album,
            phase: Phase::Reading { _reading: Reading { cancel, _task: task } },
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            focus: cx.focus_handle(),
            _data: cx.observe_global::<LibraryData>(|_, cx| cx.notify()),
        }
    }

    fn library(&self, cx: &App) -> Option<LibraryId> {
        LibraryData::global(cx).find(ItemRef::Album(self.album)).map(|(library, _)| library)
    }

    /// The name of the album and its folder.
    fn title(&self, cx: &App) -> (String, PathBuf) {
        match LibraryData::global(cx).find(ItemRef::Album(self.album)).map(|(_, title)| &title.row) {
            Some(TitleRow::Album(row)) => (row.title.clone(), row.home.folder.clone()),
            _ => Default::default(),
        }
    }

    fn step(&mut self, is_down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Ready(found) = &mut self.phase else { return };
        let Some(last) = found.picked.len().checked_sub(1) else { return };
        let cursor = match found.cursor {
            Some(cursor) if is_down => (cursor + 1).min(last),
            Some(cursor) => cursor.saturating_sub(1),
            None => 0,
        };
        found.cursor = Some(cursor);
        // The last one brings those that stay, the first one the text above.
        let line = if is_down && cursor == last { self.list.item_count() - 1 } else { cursor + 1 };
        self.list.scroll_to_reveal_item(if cursor == 0 { 0 } else { line });
        self.list.scroll_to_reveal_item(cursor + 1);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn toggle(&mut self, file: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Phase::Ready(found) = &mut self.phase {
            found.picked[file] = !found.picked[file];
            found.cursor = Some(file);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn toggle_at_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cursor = if let Phase::Ready(found) = &self.phase { found.cursor } else { None };
        match cursor {
            Some(cursor) if self.focus.is_focused(window) => self.toggle(cursor, window, cx),
            // The space is for the button that has the focus.
            _ => cx.propagate(),
        }
    }

    /// Asks first, always.
    fn write(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Ready(found) = &self.phase else { return };
        let mut writes = found.writes.clone();
        let mut picked = found.picked.iter();
        writes.files.retain(|_| picked.next() == Some(&true));
        let count = writes.files.len();
        let (album, _) = self.title(cx);
        let title = match count {
            0 => return,
            1 => tr("tags.ask_one", &[("album", &album)]),
            _ => tr("tags.ask", &[("n", &number(count)), ("album", &album)]),
        };
        let question =
            Question::new(title).about(t("tags.ask_text")).button(write_text(count)).always().dangerous().of(count);
        let asked = ask_plainly(question, window, cx);
        cx.spawn_in(window, async move |page, cx| {
            if asked.await.is_none() {
                return;
            }
            let _ = page.update_in(cx, |_, window, cx| {
                if let Some(app) = Backend::app(cx) {
                    app.start_tag_write(writes);
                    window.dispatch_action(Box::new(Back), cx);
                }
            });
        })
        .detach();
    }

    fn head(&self, found: &Found, is_wide: bool, cx: &App) -> AnyElement {
        let theme = theme(cx);
        let unchanged = found.writes.unchanged;
        let unchanged = (unchanged > 0).then(|| tr("tags.unchanged", &[("n", &number(unchanged))]));
        div()
            .w_full()
            .px(px(20.))
            .pt(px(4.))
            .pb(px(18.))
            .child(heading(&format!("{}: {}", t("tags.title"), self.title(cx).0), is_wide, cx))
            .child(
                div()
                    .mt(px(10.))
                    .max_w(px(760.))
                    .line_height(relative(1.5))
                    .text_color(theme.colors.text_muted)
                    .child(t("tags.about"))
                    .children(unchanged.map(|text| div().mt(px(6.)).child(text))),
            )
            .into_any_element()
    }

    fn row(&self, index: usize, is_wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let Phase::Ready(found) = &self.phase else { return div().into_any_element() };
        let Some(file) = index.checked_sub(1) else { return self.head(found, is_wide, cx) };
        let (_, folder) = self.title(cx);
        if let Some(write) = found.writes.files.get(file) {
            let on_click = cx.listener(move |page, _, window, cx| page.toggle(file, window, cx));
            return file_row(file, write, &folder, found.picked[file], found.cursor == Some(file), on_click, cx);
        }
        match (file - found.writes.files.len()).checked_sub(1) {
            None => div()
                .id("tags-stay")
                .role(Role::Heading)
                .px(px(20.))
                .pt(px(26.))
                .pb(px(8.))
                .font_weight(FontWeight::BOLD)
                .child(t("tags.stay"))
                .into_any_element(),
            Some(refused) => match found.writes.refused.get(refused) {
                Some((path, why)) => refused_row(refused, path, *why, &folder, cx),
                None => div().into_any_element(),
            },
        }
    }

    fn body(&self, is_wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let leave = |label| {
            let leave =
                PushButton::new("leave", t(label)).on_click(|_, window, cx| window.dispatch_action(Box::new(Back), cx));
            vec![leave.into_any_element()]
        };
        let found = match &self.phase {
            Phase::Reading { .. } => {
                return empty(t("tags.reading"), t("tags.reading_text"), false, leave("common.cancel"), cx)
                    .into_any_element();
            }
            Phase::Failed(text) => {
                return empty(t("tags.failed"), text, false, leave("common.back"), cx).into_any_element();
            }
            Phase::Ready(found) => found,
        };
        if found.writes.files.is_empty() && found.writes.refused.is_empty() {
            let text = tr("tags.nothing_text", &[("n", &number(found.writes.unchanged))]);
            return empty(t("tags.nothing"), &text, false, leave("common.back"), cx).into_any_element();
        }
        let page = cx.entity();
        let draw =
            move |index: usize, _: &mut Window, cx: &mut App| page.update(cx, |page, cx| page.row(index, is_wide, cx));
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(list(self.list.clone(), draw).size_full())
            .child(bar(&self.list))
            .into_any_element()
    }

    fn footer(&self, library: Option<LibraryId>, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let Phase::Ready(found) = &self.phase else { return None };
        let all = found.picked.len();
        if all == 0 && found.writes.refused.is_empty() {
            return None;
        }
        let count = found.picked.iter().filter(|picked| **picked).count();
        let text = if all == 0 {
            t("tags.nothing_possible").to_owned()
        } else {
            tr("tags.picked", &[("n", &number(count)), ("all", &number(all))])
        };
        let write = PushButton::new("write-tags", write_text(count))
            .danger()
            .large()
            .disabled(count == 0)
            .hint(library.and_then(|library| commands::no_changes(library, cx)))
            .on_click(cx.listener(|page, _, window, cx| page.write(window, cx)));
        Some(counter(&text, vec![write.into_any_element()], cx))
    }
}

fn write_text(files: usize) -> String {
    if files == 1 { t("tags.write_one").to_owned() } else { tr("tags.write_many", &[("n", &number(files))]) }
}

impl Focusable for TagsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TagsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let library = self.library(cx);
        let is_wide = window.viewport_size().width >= px(WIDE);
        div()
            .debug_selector(|| "tags-page".into())
            .focus_area("tags-page", t("tags.title"), &self.focus)
            .size_full()
            .flex()
            .flex_col()
            .text_color(theme(cx).colors.text)
            .on_action(cx.listener(|page, _: &MoveUp, window, cx| page.step(false, window, cx)))
            .on_action(cx.listener(|page, _: &MoveDown, window, cx| page.step(true, window, cx)))
            .on_action(cx.listener(|page, _: &ToggleSelected, window, cx| page.toggle_at_cursor(window, cx)))
            .children(library.and_then(|library| drive_notice(library, cx)))
            .child(crumb(library, Vec::new(), cx))
            .map(|page| page.child(self.body(is_wide, cx)).children(self.footer(library, cx)))
    }
}
