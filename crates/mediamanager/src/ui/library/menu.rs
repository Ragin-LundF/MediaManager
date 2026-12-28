//! The menu of a right click on a title or on the header of a column.

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::{App, Entity, px};

use super::LibraryView;
use super::bar::Bulk;
use super::columns;
use crate::app::library_data::LibraryData;
use crate::app::title::Title;
use crate::ui::user_commands;
use crate::ui::widgets::controls::icon;

/// Without a selected title the menu stays empty and does not open.
pub fn fill(menu: PopupMenu, view: &Entity<LibraryView>, cx: &App) -> PopupMenu {
    let column = view.read(cx).menu_column;
    if let Some((column, library)) = column.zip(LibraryData::global(cx).library(view.read(cx).library)) {
        return columns::fill(menu, column, library, cx);
    }
    if view.read(cx).selection.is_empty() {
        return menu;
    }
    let of_hidden = view.read(cx).selected_titles().all(Title::is_hidden);
    let can_merge = view.read(cx).can_merge();
    let menu = Bulk::menu(of_hidden, can_merge).fold(menu, |menu, bulk| {
        let obstacle = view.read(cx).bulk_obstacle(bulk, cx);
        let label = obstacle.map_or(bulk.text().to_owned(), |reason| format!("{} ({reason})", bulk.text()));
        let view = view.clone();
        menu.item(
            PopupMenuItem::new(label)
                .icon(icon(bulk.icon(), px(16.)))
                .disabled(obstacle.is_some())
                .on_click(move |_, window, cx| view.update(cx, |view, cx| view.run_bulk(bulk, window, cx))),
        )
    });
    let items: Vec<_> = view.read(cx).selected_titles().map(Title::item).collect();
    user_commands::fill(menu, view.read(cx).library, &items, cx)
}
