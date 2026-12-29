//! Moving through the titles, choosing and opening them.

use gpui_kit::{Context, Modifiers, ScrollStrategy, Window};
use mm_domain::ids::ItemRef;

use super::LibraryView;
use crate::app::actions::Go;
use crate::app::arrange::Filter;
use crate::app::commands;
use crate::app::route::Route;
use crate::app::title::Title;

impl LibraryView {
    /// Moves the cursor by titles or by rows; `extend` selects everything on the way.
    pub(super) fn step(
        &mut self,
        titles: isize,
        rows: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(layout) = self.rows.clone().filter(|_| self.place_count() > 0) else { return };
        // The first key press shows where the cursor is.
        if self.titles_focus.is_focused(window) || extend {
            let last = self.place_count() - 1;
            let moved = self.cursor.saturating_add_signed(titles).min(last);
            let moved = if rows == 0 { moved } else { layout.step(moved, rows) };
            if extend {
                self.extend_to(moved);
            } else {
                self.selection.forget_anchor();
            }
            self.cursor = moved;
        }
        self.titles_focus.focus(window, cx);
        self.scroll.scroll_to_item(layout.row_of(self.cursor), ScrollStrategy::Nearest);
        cx.notify();
    }

    pub(super) fn click(&mut self, position: usize, modifiers: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        if modifiers.shift {
            self.extend_to(position);
            self.cursor = position;
            cx.notify();
        } else if modifiers.platform || !self.selection.is_empty() {
            self.toggle(position, cx);
        } else {
            self.cursor = position;
            self.open(window, cx);
        }
    }

    fn extend_to(&mut self, position: usize) {
        let mut selection = std::mem::take(&mut self.selection);
        selection.extend(self.cursor, position, |position| self.title(position).map(Title::item));
        self.selection = selection;
    }

    pub(super) fn toggle(&mut self, position: usize, cx: &mut Context<Self>) {
        if let Some(item) = self.title(position).map(Title::item) {
            self.selection.toggle(item);
            self.cursor = position;
            cx.notify();
        }
    }

    /// A right click on a title outside the selection means that title alone.
    pub(super) fn choose_for_menu(&mut self, position: usize, cx: &mut Context<Self>) {
        let Some(item) = self.title(position).map(Title::item) else { return };
        if !self.selection.contains(item) {
            self.selection.set([item]);
            self.cursor = position;
            cx.notify();
        }
    }

    pub(super) fn select_all(&mut self, cx: &mut Context<Self>) {
        let items: Vec<ItemRef> = self.shown_titles().map(Title::item).collect();
        // A page with folders only lists no title.
        if items.is_empty() {
            return;
        }
        self.selection.set(items);
        cx.notify();
    }

    pub(super) fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(folder) = self.folders().get(self.cursor) {
            return self.open_place(folder.place.clone(), cx);
        }
        let Some(title) = self.title(self.cursor) else { return };
        let route = match title.item() {
            item if title.is_unknown() && commands::read_only(cx).is_none() => {
                Route::Match(self.library, Some([item].into()))
            }
            ItemRef::Movie(id) => Route::Movie(id),
            ItemRef::Show(id) => Route::Show(id),
            ItemRef::Album(id) => Route::Album(id),
            ItemRef::Artist(id) => Route::Artist(id),
            _ => return,
        };
        window.dispatch_action(Box::new(Go(route)), cx);
    }

    /// The title `steps` away from `item` in the order shown here; after the last comes the first.
    pub fn neighbour(&self, item: ItemRef, steps: isize) -> Option<ItemRef> {
        let count = self.arranged.shown.len();
        let position = self.shown_titles().position(|title| title.item() == item)?;
        let next = (position + count).checked_add_signed(steps)? % count;
        self.shown_titles().nth(next).filter(|_| next != position).map(Title::item)
    }

    /// Takes back the selection, then the filter.
    pub(super) fn back(&mut self, cx: &mut Context<Self>) {
        if !self.selection.is_empty() {
            self.selection.clear();
            cx.notify();
        } else if self.wants_unassigned {
            self.show_unassigned(false, cx);
        } else if self.filter.is_empty() {
            cx.propagate();
        } else {
            self.set_filter(Filter::default(), cx);
        }
    }
}
