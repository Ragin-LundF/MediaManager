//! Tags of MP3 files: what would be written, and what was.

mod files;
mod page;
mod runs;

use std::sync::Arc;

use gpui_kit::{App, ElementId};
use mm_domain::ids::{AlbumId, LibraryId, TrackId};

use super::go;
use crate::app::commands;
use crate::app::i18n::t;
use crate::app::route::Route;
use crate::app::settings_model::SettingsModel;
use crate::ui::widgets::controls::PushButton;
pub use page::tags_page;
pub use runs::TagRuns;

/// Whether the user wants the app to write into audio files at all.
pub fn is_allowed(cx: &App) -> bool {
    cx.global::<SettingsModel>().0.write_mp3_tags
}

/// Leads to the preview for the whole album. `None` unless the settings allow it.
pub fn write_button(id: impl Into<ElementId>, library: LibraryId, album: AlbumId, cx: &App) -> Option<PushButton> {
    is_allowed(cx).then(|| {
        PushButton::new(id, t("tags.write"))
            .with_icon("tags")
            .hint(commands::no_changes(library, cx))
            .on_click(move |_, window, cx| go(route(album, None), window, cx))
    })
}

pub fn route(album: AlbumId, tracks: Option<Arc<[TrackId]>>) -> Route {
    Route::WriteTags(album, tracks)
}
