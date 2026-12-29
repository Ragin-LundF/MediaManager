//! Moving through the episodes and choosing them.

use gpui_kit::{Context, Modifiers, ScrollStrategy, Window};
use mm_domain::ids::ItemRef;

use super::page::{ShowPage, Subject};
use super::seasons::State;

impl ShowPage {
    /// What stands for a block in the selection: its first episode. `None` for a hole.
    pub(super) fn item_at(&self, block: usize) -> Option<ItemRef> {
        self.seasons.blocks.get(block).filter(|block| block.state == State::Present)?;
        Some(ItemRef::Episode(self.seasons.rows(block).first()?.id))
    }

    pub(super) fn is_selected(&self, block: usize) -> bool {
        self.item_at(block).is_some_and(|item| self.selection.contains(item))
    }

    pub(super) fn selected_blocks(&self) -> impl Iterator<Item = usize> {
        (0..self.seasons.blocks.len()).filter(|block| self.is_selected(*block))
    }

    /// Without a chosen episode, left and right go to the neighbours of the show; down goes to the episodes.
    pub(super) fn move_by(
        &mut self,
        blocks: isize,
        rows: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.blocks_focus.is_focused(window) && !extend {
            return match (blocks, rows) {
                (0, 1) => self.enter(window, cx),
                (0, _) => {}
                _ => self.step_show(blocks, window, cx),
            };
        }
        let Some(lines) = self.lines.clone().filter(|_| !self.seasons.blocks.is_empty()) else { return };
        let last = self.seasons.blocks.len() - 1;
        let to =
            if rows == 0 { self.cursor.saturating_add_signed(blocks).min(last) } else { lines.step(self.cursor, rows) };
        if extend {
            self.extend_to(to);
        } else {
            self.selection.forget_anchor();
        }
        self.blocks_focus.focus(window, cx);
        self.go_to(to, cx);
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.seasons.blocks.is_empty() {
            self.blocks_focus.focus(window, cx);
            self.go_to(self.cursor, cx);
        }
    }

    /// Moves the cursor; the panel follows it.
    pub(super) fn go_to(&mut self, block: usize, cx: &mut Context<Self>) {
        self.cursor = block;
        if let Some(line) = self.lines.as_ref().and_then(|lines| lines.line_of(block)) {
            self.scroll.scroll_to_item(line, ScrollStrategy::Nearest);
        }
        self.tell_about_block(block, cx);
        cx.notify();
    }

    fn tell_about_block(&mut self, block: usize, cx: &mut Context<Self>) {
        let rows = self.seasons.rows(block);
        let is_told = matches!(self.subject, Subject::Episode(id) if rows.iter().any(|row| row.id == id));
        if let Some(first) = rows.first().filter(|_| !is_told) {
            let first = first.id;
            self.tell_about(Subject::Episode(first), cx);
        }
    }

    pub(super) fn click(&mut self, block: usize, modifiers: Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        self.blocks_focus.focus(window, cx);
        if modifiers.shift {
            self.extend_to(block);
        } else if modifiers.platform || !self.selection.is_empty() {
            self.toggle(block);
        }
        self.cursor = block;
        self.tell_about_block(block, cx);
        cx.notify();
    }

    fn toggle(&mut self, block: usize) {
        if let Some(item) = self.item_at(block) {
            self.selection.toggle(item);
        }
    }

    fn extend_to(&mut self, block: usize) {
        let mut selection = std::mem::take(&mut self.selection);
        selection.extend(self.cursor, block, |block| self.item_at(block));
        self.selection = selection;
    }

    pub(super) fn toggle_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // On a button, the space bar belongs to the button.
        if self.blocks_focus.is_focused(window) {
            self.toggle(self.cursor);
            cx.notify();
        } else {
            cx.propagate();
        }
    }

    pub(super) fn select_all(&mut self, cx: &mut Context<Self>) {
        let items: Vec<ItemRef> = (0..self.seasons.blocks.len()).filter_map(|block| self.item_at(block)).collect();
        self.selection.set(items);
        cx.notify();
    }

    /// A right click on an episode outside the selection means that episode alone.
    pub(super) fn choose_for_menu(&mut self, block: usize, cx: &mut Context<Self>) {
        if !self.is_selected(block) {
            self.selection.set(self.item_at(block));
            self.cursor = block;
            cx.notify();
        }
    }

    /// Takes back the selection, then the chosen episode or season.
    pub(super) fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selection.is_empty() {
            self.selection.clear();
            cx.notify();
        } else if self.subject != Subject::Show {
            self.tell_about(Subject::Show, cx);
            self.focus.focus(window, cx);
        } else {
            cx.propagate();
        }
    }
}
