//! Finds new, changed and vanished files of a library and takes over what NFO files say.
//!
//! What the user edited, locked or scraped stays: an existing item only gets its files and, when an NFO changed outside
//! the app, the fields of that NFO that are not locked.

mod assigned;
mod files;
mod index;
mod movies;
mod music;
mod nfo;
mod replaced;
mod shows;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use mm_domain::files::KnownFile;
use mm_domain::ids::{AlbumId, ItemRef, JobId, LibraryId, MediaFileId, RootId, Timestamp};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::library::{Library, LibraryKind, LibraryRoot};
use mm_domain::profile::Profile;
use mm_domain::settings::Settings;
use mm_scan::{FileChange, Only, RootScan, ScanError, ScanRequest, scan_root};

use crate::app::{Core, now};
use crate::jobs::{JobContext, Stop};
use crate::retry::Task;
use crate::{App, AppEvent, Reply, ScanFolder, probe, tags};
pub(crate) use assigned::add_bases;
use index::FileIndex;
pub(crate) use movies::read_new;
pub(crate) use music::{has_unknown_files, place_again, place_lyrics};
pub(crate) use nfo::{merge_user, offset_at, read_bytes};

impl App {
    /// Compares a library with its folders and stores the difference. Then a probe job follows when there are new videos.
    pub fn start_scan(&self, library: LibraryId) -> JobId {
        start(&self.core, library)
    }

    /// The same for some folders of the library only, and for the titles that lie partly in them. Without `folders` it is a
    /// scan of the whole library.
    pub fn start_folder_scan(&self, library: LibraryId, folders: Vec<ScanFolder>) -> JobId {
        start_in(&self.core, library, folders)
    }

    /// Videos that belong to no movie or show, with their absolute paths, as the last scan found them.
    pub fn unassigned_videos(&self, library: LibraryId) -> Reply<Vec<PathBuf>> {
        self.run(move |core| Ok(core.store.unassigned_videos(library)?))
    }
}

pub(crate) fn start(core: &Arc<Core>, library: LibraryId) -> JobId {
    start_in(core, library, Vec::new())
}

pub(crate) fn start_in(core: &Arc<Core>, library: LibraryId, folders: Vec<ScanFolder>) -> JobId {
    add(core, library, folders, false)
}

/// For a scan that nobody asked for: the user gets no message, also when a folder is away.
pub(crate) fn start_quietly(core: &Arc<Core>, library: LibraryId) -> JobId {
    add(core, library, Vec::new(), true)
}

/// The same for some folders.
pub(crate) fn start_folders_quietly(core: &Arc<Core>, library: LibraryId, folders: Vec<ScanFolder>) -> JobId {
    add(core, library, folders, true)
}

fn add(core: &Arc<Core>, library: LibraryId, folders: Vec<ScanFolder>, is_quiet: bool) -> JobId {
    let shared = Arc::clone(core);
    let work = move |job: &JobContext| run(&shared, library, job);
    let id = core.jobs.start_once_in(folders, JobKind::Scan, library, is_quiet, work);
    core.jobs.keep_task(id, Task::Scan(library));
    id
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
    if library.kind == LibraryKind::Music {
        // A song without its name would count as missing. What is back may be in another folder than those asked for.
        tags::start_scans(core, tags::recover(core, Some(library.id), job)?);
    }
    let settings = core.store.settings()?;
    // Somebody may have asked for it while it waited.
    let is_quiet = job.is_quiet();
    let folders = job.folders();
    let is_asked_again = library.kind == LibraryKind::Music && !folders.is_empty();
    let is_known = |folder: &&ScanFolder| library.roots.iter().any(|root| folder.path.starts_with(&root.path));
    for folder in folders.iter().filter(|folder| !is_known(folder)) {
        let label = folder.path.display().to_string();
        job.report(ItemError { item: None, label, code: ErrorCode::NotFound });
    }
    for root in &library.roots {
        let wanted = folders_in(root, &folders);
        if wanted.as_ref().is_some_and(Vec::is_empty) {
            continue;
        }
        if is_asked_again {
            let _changes = core.change_items();
            core.store.forget_damaged_tracks(root.id, wanted.as_deref())?;
        }
        let offline = scan(core, &library, root, wanted, &settings, job)?;
        if let Some(code) = offline.filter(|_| !is_quiet) {
            job.report(ItemError { item: None, label: root.path.display().to_string(), code });
        }
    }
    // After a scan of some folders, the files that are gone may just be in another one.
    if folders.is_empty() {
        replaced::join(core, &library, job)?;
    }
    if !core.store.unprobed_videos(library.id)?.is_empty() {
        probe::start(core, library.id, is_quiet);
    }
    Ok(())
}

/// The wanted folders relative to the root. `None` stands for all of it.
fn folders_in(root: &LibraryRoot, folders: &[ScanFolder]) -> Option<Vec<PathBuf>> {
    let is_whole = |folder: &ScanFolder| folder.path == root.path && !folder.is_loose;
    if folders.is_empty() || folders.iter().any(is_whole) {
        return None;
    }
    let inside = folders.iter().filter_map(|folder| folder.path.strip_prefix(&root.path).ok());
    Some(inside.map(PathBuf::from).collect())
}

/// Gives the reason when the root is offline. `wanted`: only these folders, relative to the root.
fn scan(
    core: &Core,
    library: &Library,
    root: &LibraryRoot,
    wanted: Option<Vec<PathBuf>>,
    settings: &Settings,
    job: &JobContext,
) -> Result<Option<ErrorCode>, Stop> {
    let known = core.store.known_files(library.id)?;
    // While a folder was away, anything can have changed in it.
    let wanted = if core.store.offline_roots()?.contains(&root.id) { None } else { wanted };
    let unassigned: Vec<PathBuf> = match wanted {
        Some(_) => {
            let videos = core.store.unassigned_videos(library.id)?;
            videos.iter().filter_map(|video| video.strip_prefix(&root.path).ok()).map(PathBuf::from).collect()
        }
        None => Vec::new(),
    };
    let needs_folders = matches!(library.kind, LibraryKind::Mixed | LibraryKind::Music) || wanted.is_some();
    let mut folders = if needs_folders { core.store.known_folders(library.id)? } else { Vec::new() };
    if library.kind == LibraryKind::Music && wanted.is_none() {
        // The files beside loose tracks became those of an album when the undo of a rename took the other one away.
        let of_nobody = core.store.files_above_albums(library.id)?;
        let of_nobody: HashSet<_> = of_nobody.iter().map(|file| (file.root_id, file.path.parent())).collect();
        folders.retain(|known| !of_nobody.contains(&(known.root_id, Some(&known.folder))));
    }
    let request = ScanRequest {
        kind: library.kind,
        root,
        known: &known,
        folders: &folders,
        bad_words: &settings.scan.bad_words,
        skipped_folders: &settings.scan.skipped_folders,
        only: wanted.as_deref().map(|folders| Only { folders, unassigned: &unassigned }),
    };
    let on_progress = |progress: mm_scan::ScanProgress<'_>| {
        job.set_progress(progress.files, None, || progress.current.display().to_string());
    };
    let mut found = match scan_root(&request, job.cancel_flag(), &on_progress) {
        Ok(found) => found,
        Err(ScanError::Cancelled) => return Err(Stop::Cancelled),
        Err(ScanError::Offline(reason)) => {
            set_offline(core, root, true, job)?;
            return Ok(Some(reason));
        }
    };
    set_offline(core, root, false, job)?;
    let gone: Vec<_> = found.missing.iter().copied().chain(moved_here(core, library, root, &known, &found)?).collect();
    for error in std::mem::take(&mut found.errors) {
        job.report(error);
    }

    let index = FileIndex::new(&known, &gone, mm_scan::all_files(&found));
    let profile = library.effective_profile(&settings.default_profile);
    let import = Import { core, job, library, root, profile, index, now: now() };
    if library.kind == LibraryKind::Music {
        music::import(&import, &found)?;
        return Ok(None);
    }

    // What the library knows has a place already.
    let unassigned = found.unassigned.into_iter().filter(|video| video.change == FileChange::New);
    let unassigned = unassigned.map(|video| video.path).chain(found.still_unassigned);
    if core.store.set_unassigned_videos(root.id, &unassigned.collect())? {
        job.note_news();
        job.items_changed(library.id);
    }
    let total = found.movies.len() + found.shows.len();
    if total > 0 {
        job.set_progress(0, u32::try_from(total).ok(), String::new);
    }
    let by_hand = core.store.movies_by_hand(library.id)?;
    let groups = assigned::regroup(found.movies, &by_hand, &import.index);
    movies::import(&import, &groups, &by_hand)?;
    shows::import(&import, found.shows)?;

    // Last, so that a scan that was cut off finds the same differences again.
    let _changes = core.change_items();
    job.check()?;
    import.set_missing(&found.missing)?;
    Ok(None)
}

/// Files of the other folders of the library that are in this one now, so their titles come along whichever folder is
/// scanned first.
fn moved_here(
    core: &Core,
    library: &Library,
    root: &LibraryRoot,
    known: &[KnownFile],
    found: &RootScan,
) -> mm_store::Result<Vec<MediaFileId>> {
    let new = mm_scan::all_files(found).filter(|file| file.change == FileChange::New && file.size > 0);
    let new: HashSet<_> = new.map(|file| (file.size, file.modified)).collect();
    if new.is_empty() {
        return Ok(Vec::new());
    }
    let others = library.roots.iter().filter(|other| other.id != root.id);
    // Of a drive that is away, everything looks gone.
    let others: HashMap<_, _> = others
        .filter(|other| mm_scan::looks_empty(&other.path, library.kind).is_ok_and(|is_empty| !is_empty))
        .map(|other| (other.id, &other.path))
        .collect();
    let is_gone = |file: &&KnownFile| {
        let place = others.get(&file.root_id).filter(|_| !file.missing);
        place.is_some_and(|other| other.join(&file.path).try_exists().is_ok_and(|exists| !exists))
    };
    let is_here = |file: &&KnownFile| new.contains(&(file.size, file.modified));
    let mut gone: HashSet<_> = known.iter().filter(is_here).filter(is_gone).map(|file| file.id).collect();
    if library.kind == LibraryKind::Music && !gone.is_empty() {
        // Tracks that changed on the way look like none here, but their album has moved as well.
        let by_track = core.store.albums_of_tracks(library.id)?;
        let albums_of = |file: &KnownFile| -> Vec<AlbumId> {
            let track =
                |owner: &ItemRef| if let ItemRef::Track(id) = owner { by_track.get(id).copied()? } else { None };
            file.owners.iter().filter_map(track).collect()
        };
        let moved: HashSet<_> = known.iter().filter(|file| gone.contains(&file.id)).flat_map(albums_of).collect();
        let is_beside = |file: &&KnownFile| albums_of(file).iter().any(|album| moved.contains(album));
        gone.extend(known.iter().filter(is_beside).filter(is_gone).map(|file| file.id));
    }
    Ok(gone.into_iter().collect())
}

fn set_offline(core: &Core, root: &LibraryRoot, offline: bool, job: &JobContext) -> Result<(), Stop> {
    let _changes = core.change_items();
    job.check()?;
    if core.store.offline_roots()?.contains(&root.id) != offline {
        core.store.set_root_offline(root.id, offline)?;
        job.note_news();
        core.events.send(AppEvent::LibrariesChanged);
    }
    Ok(())
}

impl Import<'_> {
    fn set_missing(&self, files: &[MediaFileId]) -> mm_store::Result<()> {
        if files.is_empty() {
            Ok(())
        } else {
            self.core.store.set_files_missing(files, true).map(|()| self.note_change())
        }
    }

    fn note_change(&self) {
        self.job.note_news();
        self.job.items_changed(self.library.id);
    }

    /// Remembers what was wrong with NFO files. Their items are stored already.
    fn note<'n>(&self, items: impl Iterator<Item = (ItemRef, &'n [nfo::Note])>) -> mm_store::Result<()> {
        self.note_in(self.root.id, items)
    }

    fn note_in<'n>(
        &self,
        root: RootId,
        items: impl Iterator<Item = (ItemRef, &'n [nfo::Note])>,
    ) -> mm_store::Result<()> {
        let mut damaged = Vec::new();
        for (item, note) in items.flat_map(|(item, notes)| notes.iter().map(move |note| (item, note))) {
            if let Some(code) = note.error {
                let label = note.path.display().to_string();
                self.job.report(ItemError { item: Some(item), label, code });
            }
            damaged.push((note.path.clone(), note.damaged));
        }
        if damaged.is_empty() { Ok(()) } else { self.core.store.set_files_damaged(root, &damaged) }
    }

    fn report(&self, label: &str, error: &mm_store::Error) {
        tracing::error!(%error, label, "cannot be stored");
        self.job.report(ItemError { item: None, label: label.to_owned(), code: ErrorCode::Internal });
    }
}
