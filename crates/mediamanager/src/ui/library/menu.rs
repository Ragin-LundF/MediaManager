//! The menu of a right click on a title, a folder or on the header of a column.

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::{App, Entity, px};

use super::LibraryView;
use super::bar::Bulk;
use super::columns;
use crate::app::commands;
use crate::app::i18n::t;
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
    if let Some(place) = view.read(cx).menu_folder.clone() {
        let scan = view.read(cx).scan_of(&place);
        let view = view.clone();
        let item = PopupMenuItem::new(t("folders.select")).icon(icon("list-checks", px(16.)));
        let menu = menu.item(item.on_click(move |_, _, cx| view.update(cx, |view, cx| view.select_folder(&place, cx))));
        let Some((library, scan)) = scan else { return menu };
        let obstacle = commands::obstacle(&scan, library, cx);
        let label = obstacle.map_or(t("bulk.scan").to_owned(), |reason| format!("{} ({reason})", t("bulk.scan")));
        return menu.item(
            PopupMenuItem::new(label)
                .icon(icon("folder-sync", px(16.)))
                .disabled(obstacle.is_some())
                .on_click(move |_, window, cx| commands::run(scan.clone(), window, cx)),
        );
    }
    if view.read(cx).selection.is_empty() {
        return menu;
    }
    let of_hidden = view.read(cx).selected_titles().all(Title::is_hidden);
    let can_merge = view.read(cx).can_merge();
    let kind = view.read(cx).other_kind(cx);
    let menu = Bulk::menu(of_hidden, can_merge, kind).fold(menu, |menu, bulk| {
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
