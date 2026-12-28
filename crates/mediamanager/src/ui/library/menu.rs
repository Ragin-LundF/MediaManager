//! The menu of a right click on a title.

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::{App, Entity, px};

use super::LibraryView;
use super::bar::Bulk;
use crate::app::title::Title;
use crate::ui::widgets::controls::icon;

/// Without a selected title the menu stays empty and does not open.
pub fn fill(menu: PopupMenu, view: &Entity<LibraryView>, cx: &App) -> PopupMenu {
    if view.read(cx).selection.is_empty() {
        return menu;
    }
    let of_hidden = view.read(cx).selected_titles().all(Title::is_hidden);
    Bulk::menu(of_hidden).fold(menu, |menu, bulk| {
        let obstacle = view.read(cx).bulk_obstacle(bulk, cx);
        let label = obstacle.map_or(bulk.text().to_owned(), |reason| format!("{} ({reason})", bulk.text()));
        let view = view.clone();
        menu.item(
            PopupMenuItem::new(label)
                .icon(icon(bulk.icon(), px(16.)))
                .disabled(obstacle.is_some())
                .on_click(move |_, window, cx| view.update(cx, |view, cx| view.run_bulk(bulk, window, cx))),
        )
    })
}
