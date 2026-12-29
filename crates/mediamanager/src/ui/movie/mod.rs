//! One movie: its opened case, and editing the data of one or several titles.

mod artwork;
mod back;
mod below;
mod bulk;
mod case;
mod edit;
mod fields;
mod gap;
mod menu;
mod page;

use gpui_kit::{App, Hsla};
use mm_domain::ids::LibraryId;

pub use bulk::page as bulk_edit_page;
pub use edit::page as edit_page;
pub use page::page;

use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;
use crate::ui::theme::theme;

pub fn library_color(library: LibraryId, cx: &App) -> Hsla {
    let name = LibraryData::global(cx).library(library).map_or_default(|library| library.color.clone());
    theme(cx).library_color(&name)
}

/// Whether saving a title of this library writes NFO files.
pub fn writes_nfo(library: LibraryId, cx: &App) -> bool {
    LibraryData::global(cx).library(library).is_some_and(|library| {
        let profile = library.effective_profile(&cx.global::<SettingsModel>().0.default_profile);
        profile.write_nfo && !profile.servers.is_empty()
    })
}
