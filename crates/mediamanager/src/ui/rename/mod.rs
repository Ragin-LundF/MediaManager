//! New file names: preview, run, history.

mod history;
mod list;
mod model;
mod outcome;
mod page;
mod rule;
mod running;

use gpui_kit::{App, AppContext as _, Window};
use mm_domain::ids::{ItemRef, LibraryId};

use crate::app::actions::{Go, ShowRename};
use crate::app::i18n::t;
use crate::app::route::Route;
use crate::ui::shell::Page;
use crate::ui::widgets::controls::{Segment, segments};

pub use history::interrupted::check as check_interrupted;
pub use model::reason_key;

/// For the given titles, or for all that need it.
pub fn page(library: LibraryId, items: Option<&[ItemRef]>, _: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(|cx| page::RenamePage::new(library, items.map(<[ItemRef]>::to_vec), cx));
    Page::new(&view, cx)
}

pub fn history_page(_: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(history::HistoryPage::new);
    Page::new(&view, cx)
}

/// The switch between the preview and the history.
fn tabs(on_history: bool, cx: &App) -> impl gpui_kit::IntoElement + use<> {
    segments(
        "rename-tabs",
        t("rename.title"),
        vec![
            Segment::new(t("rename.preview"), !on_history, |window, cx| {
                window.dispatch_action(Box::new(ShowRename), cx);
            }),
            Segment::new(t("rename.history"), on_history, |window, cx| {
                window.dispatch_action(Box::new(Go(Route::RenameHistory)), cx);
            }),
        ],
        cx,
    )
}
