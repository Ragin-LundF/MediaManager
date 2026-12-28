//! Finds new, changed and vanished files of a library and takes over what NFO files say.
//!
//! What the user edited, locked or scraped stays: an existing item only gets its files and, when an NFO changed outside
//! the app, the fields of that NFO that are not locked.

mod files;
mod index;
mod movies;
mod nfo;
mod shows;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use mm_domain::ids::{ItemRef, JobId, LibraryId, RootId, Timestamp};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::library::{Library, LibraryRoot};
use mm_domain::profile::Profile;
use mm_domain::settings::Settings;
use mm_scan::{ScanError, ScanRequest, scan_root};

use crate::app::{Core, now};
use crate::jobs::{JobContext, Stop};
use crate::{App, AppEvent, Reply, probe};
use index::FileIndex;
pub(crate) use nfo::{offset_at, read_bytes};

impl App {
    /// Compares a library with its folders and stores the difference. Then a probe job follows when there are new videos.
    pub fn start_scan(&self, library: LibraryId) -> JobId {
        start(&self.core, library)
    }

    /// Videos that belong to no movie or show, with their absolute paths, as the last scan since the start of the app
    /// found them.
    pub fn unassigned_videos(&self, library: LibraryId) -> Reply<Vec<PathBuf>> {
        self.run(move |core| {
            let library = core.store.libraries()?.into_iter().find(|stored| stored.id == library);
            Ok(library.map_or_default(|library| core.unassigned.of(&library)))
        })
    }
}

pub(crate) fn start(core: &Arc<Core>, library: LibraryId) -> JobId {
    let shared = Arc::clone(core);
    core.jobs.start_once(JobKind::Scan, library, move |job| run(&shared, library, job))
}

/// Videos without an item by root.
// shortcut: kept in memory only, so it is empty until the first scan; needs a table when it must survive a restart.
#[derive(Default)]
pub(crate) struct Unassigned(Mutex<HashMap<RootId, Vec<PathBuf>>>);

impl Unassigned {
    fn set(&self, root: RootId, videos: Vec<PathBuf>) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(root, videos);
    }

    pub fn of(&self, library: &Library) -> Vec<PathBuf> {
        let videos = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let of_root = |root: &LibraryRoot| {
            videos.get(&root.id).into_iter().flatten().map(|path| root.path.join(path)).collect::<Vec<_>>()
        };
        library.roots.iter().flat_map(of_root).collect()
    }
}

/// The import of what a scan found in one root folder.
struct Import<'a> {
    core: &'a Core,
    job: &'a JobContext,
    library: &'a Library,
    root: &'a LibraryRoot,
    profile: &'a Profile,
    index: FileIndex<'a>,
    now: Timestamp,
}

fn run(core: &Arc<Core>, library: LibraryId, job: &JobContext) -> Result<(), Stop> {
    let library = core.store.libraries()?.into_iter().find(|stored| stored.id == library);
    let library = library.ok_or_else(|| Stop::failed("", ErrorCode::NotFound))?;
    let settings = core.store.settings()?;
    for root in &library.roots {
        scan(core, &library, root, &settings, job)?;
    }
    if !core.store.unprobed_videos(library.id)?.is_empty() {
        probe::start(core, library.id);
    }
    Ok(())
}

fn scan(core: &Core, library: &Library, root: &LibraryRoot, settings: &Settings, job: &JobContext) -> Result<(), Stop> {
    let known = core.store.known_files(library.id)?;
    let request = ScanRequest {
        kind: library.kind,
        root,
        known: &known,
        bad_words: &settings.scan.bad_words,
        skipped_folders: &settings.scan.skipped_folders,
    };
    let on_progress = |progress: mm_scan::ScanProgress<'_>| {
        job.set_progress(progress.files, None, || progress.current.display().to_string());
    };
    let found = match scan_root(&request, job.cancel_flag(), &on_progress) {
        Ok(found) => found,
        Err(ScanError::Cancelled) => return Err(Stop::Cancelled),
        Err(ScanError::Offline(reason)) => {
            job.report(ItemError { item: None, label: root.path.display().to_string(), code: reason });
            return set_offline(core, root, true, job);
        }
    };
    set_offline(core, root, false, job)?;
    for error in found.errors {
        job.report(error);
    }

    core.unassigned.set(root.id, found.unassigned.into_iter().map(|video| video.path).collect());
    let index = FileIndex::new(&known, &found.missing, &found.movies, &found.shows);
    let profile = library.effective_profile(&settings.default_profile);
    let import = Import { core, job, library, root, profile, index, now: now() };
    let total = found.movies.len() + found.shows.len();
    if total > 0 {
        job.set_progress(0, u32::try_from(total).ok(), String::new);
    }
    movies::import(&import, &found.movies)?;
    shows::import(&import, found.shows)?;

    // Last, so that a scan that was cut off finds the same differences again.
    let _changes = core.change_items();
    job.check()?;
    if !found.missing.is_empty() {
        core.store.set_files_missing(&found.missing, true)?;
        job.items_changed(library.id);
    }
    Ok(())
}

fn set_offline(core: &Core, root: &LibraryRoot, offline: bool, job: &JobContext) -> Result<(), Stop> {
    let _changes = core.change_items();
    job.check()?;
    if core.store.offline_roots()?.contains(&root.id) != offline {
        core.store.set_root_offline(root.id, offline)?;
        core.events.send(AppEvent::LibrariesChanged);
    }
    Ok(())
}

impl Import<'_> {
    /// Remembers what was wrong with NFO files. Their items are stored already.
    fn note<'n>(&self, items: impl Iterator<Item = (ItemRef, &'n [nfo::Note])>) -> mm_store::Result<()> {
        let mut damaged = Vec::new();
        for (item, note) in items.flat_map(|(item, notes)| notes.iter().map(move |note| (item, note))) {
            if let Some(code) = note.error {
                let label = note.path.display().to_string();
                self.job.report(ItemError { item: Some(item), label, code });
            }
            damaged.push((note.path.clone(), note.damaged));
        }
        if damaged.is_empty() { Ok(()) } else { self.core.store.set_files_damaged(self.root.id, &damaged) }
    }

    fn report(&self, label: &str, error: &mm_store::Error) {
        tracing::error!(%error, label, "cannot be stored");
        self.job.report(ItemError { item: None, label: label.to_owned(), code: ErrorCode::Internal });
    }
}
