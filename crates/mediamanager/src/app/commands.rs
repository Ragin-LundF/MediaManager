//! The one place where the UI asks `mm-app` to do something. Views build a [`Command`], show [`obstacle`] on a control
//! that cannot work now, and call [`run`]. What comes of it arrives through `LibraryData` or as a toast.

use gpui_kit::{App, Window};
use mm_app::{BulkChange, Patience, Reply, ScrapeOptions};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{EpisodeId, ItemRef, JobId, LibraryId, RenameRunId};
use mm_domain::rename::RenamePlan;

use super::backend::{Backend, error_text, show_jobs};
use super::i18n::t;
use super::library_data::{LibraryData, Trouble};
use super::library_look::Looks;
use super::settings_model::SettingsModel;
use crate::ui::widgets::{toast, toast_anywhere, toast_with_undo};

/// The items of a command belong to its library.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Reads the folders of a library again.
    Scan(LibraryId),
    WriteNfo(LibraryId, Vec<ItemRef>),
    /// Like [`Self::WriteNfo`], also over files that cannot be read as a whole; those go to the trash. Ask first.
    ReplaceNfo(LibraryId, Vec<ItemRef>),
    /// Does the work of an ended job again, for what it had problems with.
    Retry(JobId),
    /// Matches what is clear and gets the metadata. The rest waits for the user.
    Match(LibraryId, Vec<ItemRef>, ScrapeOptions),
    /// Downloads the best artwork: one kind, or all that the library lacks.
    GetArtwork(LibraryId, Vec<ItemRef>, Option<ArtworkKind>),
    Change(LibraryId, Vec<ItemRef>, BulkChange),
    /// Forgets the items; their files stay, so the next scan finds them again.
    Remove(Vec<ItemRef>),
    /// Keeps movies and shows out of sight for good, or shows them again.
    Hide(Vec<ItemRef>, bool),
    /// Moves the items with their files to the trash.
    Trash(LibraryId, Vec<ItemRef>),
}

/// Why `command` cannot run on titles of `library` now, for a tooltip. `None` when it can.
pub fn obstacle(command: &Command, library: LibraryId, cx: &App) -> Option<&'static str> {
    match command {
        // Finds out whether the drive is back.
        Command::Scan(_) | Command::Remove(_) | Command::Hide(..) => {
            Backend::app(cx).is_none().then(|| t("command.demo"))
        }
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
        Command::ReplaceNfo(library, items) => {
            app.start_nfo_write(library, items, true);
        }
        Command::Retry(job) => {
            if app.retry_job(job).is_none() {
                toast(t("error.not_found"), window, cx);
            }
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
            tell_failure(app.remove_items(items), cx);
        }
        Command::Hide(items, hidden) => {
            tell_failure(app.set_hidden(items.clone(), hidden), cx);
            if hidden {
                let undo =
                    move |window: &mut Window, cx: &mut App| run(Command::Hide(items.clone(), false), window, cx);
                toast_with_undo(t("bulk.hidden"), undo, window, cx);
            }
        }
    }
}

/// For work whose result shows by itself.
fn tell_failure(work: Reply<()>, cx: &App) {
    cx.spawn(async move |cx| {
        if let Err(error) = work.await {
            cx.update(|cx| toast_anywhere(error_text(&error), cx));
        }
    })
    .detach();
}

/// Runs exactly this preview; only the rename page calls it, with the preview on screen. `None` in demo mode.
pub fn start_rename(library: LibraryId, plan: RenamePlan, cx: &App) -> Option<JobId> {
    Some(Backend::app(cx)?.start_rename(library, plan))
}

pub fn undo_rename(run: RenameRunId, cx: &App) -> Option<JobId> {
    Some(Backend::app(cx)?.undo_rename(run))
}

/// Looks for new files in all libraries, unless the user does not want it.
pub fn scan_at_start(cx: &App) {
    if let Some(app) = Backend::app(cx).filter(|_| cx.global::<SettingsModel>().0.scan.at_start) {
        for library in LibraryData::global(cx).libraries() {
            app.start_scan(library.id);
        }
    }
}

/// From now on libraries are scanned when their folders change, and in the interval of the settings.
pub fn scan_by_itself(cx: &App) {
    if let Some(app) = Backend::app(cx) {
        let libraries = LibraryData::global(cx).libraries().iter();
        let last = libraries.filter_map(|library| Some((library.id, Looks::last_scan(library.id, cx)?)));
        app.scan_by_itself(last.collect(), Patience::default());
    }
}

/// Leaves an interrupted rename as it is.
pub fn keep_rename(run: RenameRunId, cx: &App) {
    if let Some(app) = Backend::app(cx) {
        tell_failure(app.keep_rename(run), cx);
    }
}

/// Whether the user wants to have these episodes.
pub fn set_not_collecting(episodes: Vec<EpisodeId>, not_collecting: bool, cx: &App) {
    if let Some(app) = Backend::app(cx) {
        tell_failure(app.set_not_collecting(episodes, not_collecting), cx);
    }
}

pub fn cancel_job(job: JobId, cx: &App) {
    if let Some(app) = Backend::app(cx) {
        app.cancel_job(job);
    }
}

/// Forgets jobs that ended, with their errors.
pub fn dismiss_jobs(jobs: &[JobId], cx: &mut App) {
    if let Some(app) = Backend::app(cx) {
        for job in jobs {
            app.dismiss_job(*job);
        }
        show_jobs(cx);
    } else {
        LibraryData::update(cx, |data| data.forget_jobs(jobs));
    }
}
