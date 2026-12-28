//! The one place where the UI asks `mm-app` to do something. Views build a [`Command`], show [`obstacle`] on a control
//! that cannot work now, and call [`run`]. What comes of it arrives through `LibraryData` or as a toast.

use gpui_kit::{App, Window};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, LibraryId};

use super::backend::Backend;
use super::i18n::t;
use super::library_data::{LibraryData, Trouble};
use crate::ui::widgets::toast;

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Reads the folders of a library again.
    Scan(LibraryId),
    WriteNfo(Vec<ItemRef>),
    /// Downloads the best artwork: one kind, or all that the library lacks.
    GetArtwork(Vec<ItemRef>, Option<ArtworkKind>),
    SetWatched(Vec<ItemRef>, bool),
}

/// Why `command` cannot run on titles of `library` now, for a tooltip. `None` when it can.
pub fn obstacle(command: &Command, library: LibraryId, cx: &App) -> Option<&'static str> {
    if Backend::app(cx).is_none() {
        return Some(t("command.demo"));
    }
    let trouble = LibraryData::global(cx).trouble(library);
    match command {
        // Finds out whether the drive is back.
        Command::Scan(_) => None,
        _ if matches!(trouble, Some(Trouble::DriveMissing { is_whole_library: true, .. })) => {
            Some(t("command.offline"))
        }
        // B11: call the use case in `run` and remove the command from this line.
        Command::WriteNfo(_) | Command::GetArtwork(..) | Command::SetWatched(..) => Some(t("command.not_ready")),
    }
}

/// Starts `command`. Progress shows in the activity, problems as a toast.
#[expect(clippy::needless_pass_by_value, reason = "use cases will take the items")]
pub fn run(command: Command, window: &mut Window, cx: &mut App) {
    let Some(app) = Backend::app(cx) else {
        toast(t("command.demo"), window, cx);
        return;
    };
    match command {
        Command::Scan(library) => {
            app.start_scan(library);
        }
        Command::WriteNfo(_) | Command::GetArtwork(..) | Command::SetWatched(..) => {
            toast(t("command.not_ready"), window, cx);
        }
    }
}
