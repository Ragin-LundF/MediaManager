//! Finishes what a crash or a lost drive cut off: a song whose old file is gone gets its name back from the copy beside
//! it. At the start, before each scan of its library, and when its drive is back.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::library::LibraryKind;
use mm_files::{FileError, LibraryRoot, TagWriteError};
use tokio::task::spawn_blocking;
use tokio::time::sleep;

use super::journal::{self, Entry, Run, State, all, has_unsettled, ids};
use super::music_libraries;
use super::reread::read_again;
pub(crate) use super::run::start_scans;
use super::run::{Place, Touched, current, recorded};
use crate::app::Core;
use crate::error::io_code;
use crate::jobs::{JobContext, Stop};

/// How often a drive that is away is looked for.
const DRIVE_CHECK: Duration = if cfg!(test) { Duration::from_millis(20) } else { Duration::from_mins(1) };

/// When the app starts, before anything else can need the files.
pub(crate) fn start_at_open(core: &Arc<Core>) {
    if has_unsettled(&core.folder) {
        start(core);
    }
}

pub(super) fn start(core: &Arc<Core>) {
    let shared = Arc::clone(core);
    core.jobs.start_quietly(JobKind::RestoreTags, move |job| {
        let touched = recover(&shared, None, job)?;
        start_scans(&shared, touched);
        Ok(())
    });
}

/// Looks after each file whose write or restore has no recorded end, in one library or in all. Gives the folders in which
/// it found something out. No job that uses the files may run meanwhile.
pub(crate) fn recover(core: &Arc<Core>, only: Option<LibraryId>, job: &JobContext) -> Result<Touched, Stop> {
    let for_job = core.for_job(job);
    let mut touched = Touched::new();
    let mut is_waiting = false;
    for id in ids(&core.folder) {
        job.check()?;
        let _changes = core.change_items();
        // Unreadable ones are in the log of the start.
        let Ok(mut run) = Run::load(&core.folder, id) else { continue };
        if run.is_settled() {
            continue;
        }
        let before = run.clone();
        let libraries = music_libraries(core)?;
        let mut entries = Vec::new();
        for mut entry in std::mem::take(&mut run.entries) {
            let place = recorded(&libraries, &entry);
            let is_meant = only.is_none_or(|only| place.as_ref().is_some_and(|place| place.library.id == only));
            if entry.state == State::Done || !is_meant {
                entries.push(entry);
                continue;
            }
            let backup = before.backup(&core.folder, &entry);
            if backup.try_exists().is_ok_and(|exists| !exists) {
                // The old tags are safe before anything happens to a file, so nothing has.
                continue;
            }
            // Something with another name is another file.
            let now = current(core, &libraries, &entry)?.filter(|now| now.path.file_name() == entry.path.file_name());
            let places = place.into_iter().chain(now);
            match find(&for_job, &entry, places, &backup) {
                Found::Here(place, copies) => {
                    entry.state = State::Done;
                    for copy in copies {
                        let (item, label) = (Some(ItemRef::Album(run.album)), copy.display().to_string());
                        job.report(ItemError { item, label, code: ErrorCode::CopyBeside });
                        job.say_aloud();
                    }
                    read_again(core, &place)?;
                    touched.insert((place.library.id, place.folder()));
                }
                Found::Away => is_waiting = true,
                Found::Nowhere(why) => {
                    if entry.state == State::Open {
                        job.report(ItemError {
                            item: Some(ItemRef::Album(run.album)),
                            label: entry.root_path.join(&entry.path).display().to_string(),
                            code: why,
                        });
                        job.say_aloud();
                    }
                    entry.state = State::Lost;
                }
            }
            entries.push(entry);
        }
        run.entries = entries;
        let saved = match run.entries.is_empty() {
            true => journal::remove(&core.folder, run.id),
            false if run != before => run.save(&core.folder),
            false => Ok(()),
        };
        saved.map_err(|error| Stop::failed("", io_code(&error)))?;
    }
    if is_waiting {
        wait_for_drive(core);
    }
    Ok(touched)
}

enum Found<'a> {
    /// There is a file, now or all the time. Copies of it can still lie beside it.
    Here(Place<'a>, Vec<PathBuf>),
    /// The drive is away.
    Away,
    Nowhere(ErrorCode),
}

fn find<'a>(
    core: &Core,
    entry: &Entry,
    places: impl Iterator<Item = Place<'a>>,
    backup: &std::path::Path,
) -> Found<'a> {
    let mut found = Found::Nowhere(ErrorCode::NotFound);
    for place in places {
        let Some(root) = LibraryRoot::open(place.root_path).ok().filter(|_| is_there(&place)) else {
            found = Found::Away;
            continue;
        };
        match core.recover_tags(&root, &place.path, backup) {
            Ok(is_back) => {
                tracing::info!(is_back, path = %place.path.display(), "a song that was in work is in its place");
                let copies = root.tag_copies(&place.path, backup).unwrap_or_else(|error| {
                    tracing::warn!(%error, path = %place.path.display(), "no look for copies beside a song");
                    Vec::new()
                });
                return Found::Here(place, copies);
            }
            // It may just have gone.
            Err(_) if !is_there(&place) => found = Found::Away,
            Err(error) => {
                tracing::error!(%error, path = %entry.path.display(), "a song that was in work is not in its place");
                if let Found::Nowhere(code) = &mut found
                    && !matches!(error, TagWriteError::File(FileError::NotFound))
                {
                    *code = super::code(&error);
                }
            }
        }
    }
    found
}

/// The folder a share was mounted at can stay without it.
fn is_there(place: &Place<'_>) -> bool {
    mm_scan::looks_empty(place.root_path, LibraryKind::Music).is_ok_and(|is_empty| !is_empty)
}

/// Starts [`recover`] when a drive with an unfinished file is back. There is one such wait at most.
fn wait_for_drive(core: &Arc<Core>) {
    if core.waits_for_songs.swap(true, Ordering::Relaxed) {
        return;
    }
    let core = Arc::clone(core);
    core.jobs.runtime().clone().spawn(async move {
        loop {
            sleep(DRIVE_CHECK).await;
            let shared = Arc::clone(&core);
            // The answer of a drive can take long.
            let is_back = spawn_blocking(move || is_any_back(&shared)).await.unwrap_or(None);
            match is_back {
                Some(false) => continue,
                // Before the start, whose job may have to wait again.
                Some(true) => {
                    core.waits_for_songs.store(false, Ordering::Relaxed);
                    start(&core);
                }
                None => core.waits_for_songs.store(false, Ordering::Relaxed),
            }
            break;
        }
    });
}

/// `None` when nothing is unfinished any more.
fn is_any_back(core: &Core) -> Option<bool> {
    let runs = all(&core.folder);
    let mut open = runs.iter().flat_map(|run| &run.entries).filter(|entry| entry.state == State::Open).peekable();
    open.peek()?;
    let libraries = music_libraries(core).ok()?;
    Some(open.any(|entry| recorded(&libraries, entry).is_some_and(|place| is_there(&place))))
}
