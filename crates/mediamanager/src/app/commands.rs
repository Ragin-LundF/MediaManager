//! The one place where the UI asks `mm-app` to do something. Views build a [`Command`], show [`obstacle`] on a control
//! that cannot work now, and call [`run`]. What comes of it arrives through `LibraryData` or as a toast.

use gpui_kit::{App, Window};
use mm_app::{BulkChange, ScrapeOptions};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, JobId, LibraryId, RenameRunId};
use mm_domain::rename::RenamePlan;

use super::backend::{Backend, error_text};
use super::i18n::t;
use super::library_data::{LibraryData, Trouble};
use crate::ui::widgets::{toast, toast_anywhere};

/// The items of a command belong to its library.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Reads the folders of a library again.
    Scan(LibraryId),
    WriteNfo(LibraryId, Vec<ItemRef>),
    /// Matches what is clear and gets the metadata. The rest waits for the user.
    Match(LibraryId, Vec<ItemRef>, ScrapeOptions),
    /// Downloads the best artwork: one kind, or all that the library lacks.
    GetArtwork(LibraryId, Vec<ItemRef>, Option<ArtworkKind>),
    Change(LibraryId, Vec<ItemRef>, BulkChange),
    /// Forgets the items; their files stay.
    Remove(Vec<ItemRef>),
    /// Moves the items with their files to the trash.
    Trash(LibraryId, Vec<ItemRef>),
}

/// Why `command` cannot run on titles of `library` now, for a tooltip. `None` when it can.
pub fn obstacle(command: &Command, library: LibraryId, cx: &App) -> Option<&'static str> {
    match command {
        // Finds out whether the drive is back.
        Command::Scan(_) | Command::Remove(_) => Backend::app(cx).is_none().then(|| t("command.demo")),
        _ => no_changes(library, cx),
    }
}

/// Why nothing of `library` can be changed now.
pub fn no_changes(library: LibraryId, cx: &App) -> Option<&'static str> {
    if Backend::app(cx).is_none() {
        return Some(t("command.demo"));
    }
    let trouble = LibraryData::global(cx).trouble(library);
    let is_offline = matches!(trouble, Some(Trouble::DriveMissing { is_whole_library: true, .. }));
    is_offline.then(|| t("command.offline"))
}

/// Starts `command`. Progress shows in the activity, problems as a toast.
pub fn run(command: Command, window: &mut Window, cx: &mut App) {
    let Some(app) = Backend::app(cx) else {
        toast(t("command.demo"), window, cx);
        return;
    };
    match command {
        Command::Scan(library) => {
            app.start_scan(library);
        }
        Command::WriteNfo(library, items) => {
            app.start_nfo_write(library, items, false);
        }
        Command::Match(library, items, options) => {
            app.start_scrape(library, items, options);
        }
        Command::GetArtwork(library, items, kind) => {
            app.start_artwork(library, items, kind.map(|kind| vec![kind]));
        }
        Command::Change(library, items, change) => {
            app.start_change(library, items, change);
        }
        Command::Trash(library, items) => {
            app.start_trash(library, items);
        }
        Command::Remove(items) => {
            let removed = app.remove_items(items);
            cx.spawn(async move |cx| {
                if let Err(error) = removed.await {
                    cx.update(|cx| toast_anywhere(error_text(&error), cx));
                }
            })
            .detach();
        }
    }
}

/// Runs exactly this preview; only the rename page calls it, with the preview on screen. `None` in demo mode.
pub fn start_rename(library: LibraryId, plan: RenamePlan, cx: &App) -> Option<JobId> {
    Some(Backend::app(cx)?.start_rename(library, plan))
}

pub fn undo_rename(run: RenameRunId, cx: &App) -> Option<JobId> {
    Some(Backend::app(cx)?.undo_rename(run))
}

pub fn cancel_job(job: JobId, cx: &App) {
    if let Some(app) = Backend::app(cx) {
        app.cancel_job(job);
    }
}
