//! What deleted and replaced videos leave behind: found on request, and moved to the trash when the user picks it.
//!
//! `read` reads the folders, `known` says what the libraries need, `judge` decides. The same code looks again right before
//! something goes, and only what is exactly as it was shown does.

mod judge;
mod known;
mod read;

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use mm_domain::ids::{ItemRef, JobId, LibraryId, MovieId, RootId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::library::LibraryKind;
use mm_files::{FileError, LibraryRoot, volume};
use mm_naming::path_key;
use mm_scan::looks_empty;
use rayon::prelude::*;

use crate::app::Core;
use crate::items::Scope;
use crate::jobs::{JobContext, Stop};
use crate::rename::{has_link, patterns_of};
use crate::{App, Error, FileChangeKind, Reply, WritePreview};
use judge::{Around, Judge};
use known::{Entry, Known};
use read::{Folder, Reader, Type};

/// What changed since then may still be in work.
const RECENT: Duration = Duration::from_hours(24);
/// So many videos nobody deletes by hand at once, if they are most of a library folder.
const MANY: usize = 10;
/// Network drives answer many requests at once.
const THREADS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LeftoverKind {
    /// Also with empty folders in it.
    EmptyFolder,
    /// A folder with nothing but NFO files, images and subtitles.
    NoVideo,
    /// A short video beside its film, or a folder of them.
    Sample,
    /// A file on the list of the user.
    Unwanted,
}

/// A file, or a folder with all that is in it.
#[derive(Debug, Clone)]
pub struct Leftover {
    pub library: LibraryId,
    pub root: RootId,
    pub kind: LeftoverKind,
    /// Relative to the root.
    pub path: PathBuf,
    pub size: u64,
    /// The folder before what is in it.
    seen: Vec<Seen>,
    origin: Arc<Origin>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    path: PathBuf,
    is_folder: bool,
    size: u64,
    modified: Option<SystemTime>,
}

/// What a look at one root goes by.
#[derive(Debug)]
struct Origin {
    /// Where the links in the libraries lead.
    links: BTreeSet<String>,
    limit: SystemTime,
    volume: u64,
}

impl Leftover {
    /// An invented one, for the demo mode. A folder has `files`, each with its size.
    #[must_use]
    pub fn sample(
        library: LibraryId,
        root: RootId,
        kind: LeftoverKind,
        path: PathBuf,
        size: u64,
        files: &[(&str, u64)],
    ) -> Self {
        let origin = Origin { links: BTreeSet::new(), limit: SystemTime::UNIX_EPOCH, volume: 0 };
        let seen = |path: PathBuf, is_folder, size| Seen { path, is_folder, size, modified: None };
        let files_seen = files.iter().map(|(name, size)| seen(path.join(name), false, *size));
        let seen = std::iter::once(seen(path.clone(), !files.is_empty(), 0)).chain(files_seen).collect();
        Self { library, root, kind, path, size, seen, origin: Arc::new(origin) }
    }

    /// What is in a folder: paths below it, whether that is a folder, and the size.
    pub fn content(&self) -> impl Iterator<Item = (&Path, bool, u64)> {
        let inside = self.seen.iter().skip(1);
        inside.map(|seen| (seen.path.strip_prefix(&self.path).unwrap_or(&seen.path), seen.is_folder, seen.size))
    }

    /// How many files go with it.
    #[must_use]
    pub fn files(&self) -> usize {
        self.seen.iter().filter(|seen| !seen.is_folder).count()
    }
}

#[derive(Debug, Clone, Default)]
pub struct Leftovers {
    /// By kind, then by library and path.
    pub found: Vec<Leftover>,
    /// Library folders that were not looked at, because their drives are away.
    pub away: Vec<PathBuf>,
    /// Library folders that hold too few of the videos the library knows. As if a part of a drive were away, so nothing
    /// in them is listed.
    pub incomplete: Vec<PathBuf>,
}

/// A look at libraries that is under way. Copies are the same one.
#[derive(Debug, Clone)]
pub struct Look(Arc<Looking>);

#[derive(Debug)]
struct Looking {
    now: SystemTime,
    is_cancelled: AtomicBool,
    folders: AtomicUsize,
}

impl Default for Look {
    fn default() -> Self {
        Self::at(SystemTime::now())
    }
}

impl Look {
    /// With another time as now, for tests.
    #[must_use]
    pub fn at(now: SystemTime) -> Self {
        Self(Arc::new(Looking { now, is_cancelled: AtomicBool::new(false), folders: AtomicUsize::new(0) }))
    }

    pub fn cancel(&self) {
        self.0.is_cancelled.store(true, Ordering::Relaxed);
    }

    /// Folders that were read so far.
    #[must_use]
    pub fn folders(&self) -> usize {
        self.0.folders.load(Ordering::Relaxed)
    }
}

impl App {
    /// Looks for leftovers in these libraries; nothing is changed. Libraries with music are left out. `None` when it was
    /// cancelled.
    pub fn find_leftovers(&self, libraries: Vec<LibraryId>, look: Look) -> Reply<Option<Leftovers>> {
        self.run(move |core| find(core, &libraries, &look))
    }

    /// Those that are still there.
    pub fn remaining_leftovers(&self, leftovers: Vec<Leftover>) -> Reply<Vec<Leftover>> {
        self.run(move |core| {
            let libraries = core.store.libraries()?;
            let roots: Vec<_> = libraries.iter().flat_map(|library| &library.roots).collect();
            let is_there = |leftover: &Leftover| {
                let root = roots.iter().find(|root| root.id == leftover.root);
                // On a drive that is away, everything is still there.
                root.is_some_and(|root| match root.path.join(&leftover.path).try_exists() {
                    Ok(is_there) => is_there || !root.path.is_dir(),
                    Err(_) => true,
                })
            };
            Ok(leftovers.into_iter().filter(is_there).collect())
        })
    }

    /// Fills `preview` with what [`Self::start_cleanup`] would do now. Leftovers that are different by now are not in it.
    pub fn preview_cleanup(&self, leftovers: Vec<Leftover>, preview: WritePreview) -> Reply<()> {
        self.run(move |core| {
            let copy = core.copy()?;
            let mut known = Known::read(&copy)?;
            let around = Around::default();
            // The user picked paths, not items.
            preview.look(&copy, ItemRef::Movie(MovieId::NEW), |copy| {
                for leftover in &leftovers {
                    if preview.is_cancelled() || core.jobs.is_closed() {
                        return Err(Error::Internal);
                    }
                    if let Err(code) = remove(copy, &mut known, &around, leftover, &|| false)? {
                        tracing::info!(?code, path = %leftover.path.display(), "is no leftover any more");
                    }
                    preview.advance();
                }
                Ok(())
            })
        })
    }

    /// Moves leftovers to the trash, a folder as a whole. Each is looked at again before; one that is not exactly as it
    /// was found stays and is reported as [`ErrorCode::Changed`].
    pub fn start_cleanup(&self, leftovers: Vec<Leftover>) -> JobId {
        let core = Arc::clone(&self.core);
        // Of no library: nothing else may write anywhere meanwhile.
        self.core.jobs.start(JobKind::Trash, None, move |job| clean_up(&core.for_job(job), &leftovers, job))
    }
}

fn clean_up(core: &Core, leftovers: &[Leftover], job: &JobContext) -> Result<(), Stop> {
    let mut known = Known::read(core)?;
    let around = Around::default();
    job.set_progress(0, u32::try_from(leftovers.len()).ok(), String::new);
    for leftover in leftovers {
        job.check()?;
        let label = leftover.path.display().to_string();
        let result = job.guard(&label, || {
            let _changes = core.change_items();
            remove(core, &mut known, &around, leftover, &|| job.is_cancelled())
        });
        // A panic is reported.
        match result.transpose()? {
            Some(Ok(())) => job.items_changed(leftover.library),
            // The look before it goes was cut off.
            Some(Err(reason)) if reason != ErrorCode::DeletedInPart && job.is_cancelled() => {
                return Err(Stop::Cancelled);
            }
            Some(Err(reason)) => {
                if reason == ErrorCode::DeletedInPart {
                    job.items_changed(leftover.library);
                }
                job.report(ItemError { item: None, label: label.clone(), code: reason });
            }
            None => {}
        }
        job.advance(|| label);
    }
    Ok(())
}

/// Moves one to the trash if it is still what was found. The caller holds [`Core::change_items`], or works on a copy.
fn remove(
    core: &Core,
    known: &mut Known,
    around: &Around,
    leftover: &Leftover,
    is_cancelled: &(dyn Fn() -> bool + Sync),
) -> mm_store::Result<Result<(), ErrorCode>> {
    if core.store.libraries()? != known.libraries {
        *known = Known::read(core)?;
    }
    let is_library = known.libraries.iter().any(|library| library.id == leftover.library);
    if !is_library || core.store.offline_roots()?.contains(&leftover.root) {
        return Ok(Err(ErrorCode::NotFound));
    }
    let scope = Scope::load(&core.store, leftover.library)?;
    core.note_title(&scope.library.name);
    let root = match scope.open_root(leftover.root) {
        Ok(root) => root,
        Err(error) => return Ok(Err(error.code())),
    };
    let mut deleted = Vec::new();
    let result = (|| {
        let check = || check(core, &scope, known, &root, around, leftover, is_cancelled);
        check()?;
        let entries: Vec<&Path> = leftover.seen.iter().map(|seen| seen.path.as_path()).collect();
        core.move_to_trash_or(&root, &leftover.path, || {
            // The try to use the trash took its time.
            check()?;
            root.delete_only(&entries, &mut deleted)
        })?;
        Ok(())
    })();
    let (gone, result) = match result {
        Ok(()) => (vec![leftover.path.clone()], Ok(())),
        Err(error) => {
            let error: FileError = error;
            tracing::warn!(%error, path = %leftover.path.display(), deleted = deleted.len(), "the leftover stays");
            if deleted.is_empty() {
                return Ok(Err(error.code()));
            }
            // What is gone for good is told file by file.
            for path in &deleted {
                core.file_changed(root.path(), path);
                core.note_file(root.path(), path, FileChangeKind::Deleted);
            }
            (deleted, Err(ErrorCode::DeletedInPart))
        }
    };
    // As the next scan would do.
    let keys: Vec<String> = gone.iter().map(|path| path_key(&root.path().join(path))).collect();
    let gone = keys.iter().flat_map(|key| known.at_or_below(key)).filter(|entry| !entry.file.missing);
    let gone: Vec<_> = gone.map(|entry| entry.file.id).collect();
    if !gone.is_empty() {
        core.store.set_files_missing(&gone, true)?;
    }
    Ok(result)
}

/// Fails unless everything is as it was found, and still a leftover.
fn check(
    core: &Core,
    scope: &Scope,
    known: &Known,
    root: &LibraryRoot,
    around: &Around,
    leftover: &Leftover,
    is_cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<(), FileError> {
    let Leftover { path, origin, .. } = leftover;
    root.resolve(path)?.symlink_metadata()?;
    if volume(&root.path().metadata()?) != origin.volume || has_link(root.path(), path) {
        return Err(FileError::Changed);
    }
    let count = AtomicUsize::new(0);
    let reader = reader(scope, known, root, origin.limit, origin.volume, is_cancelled, &count);
    let judge = Judge {
        core,
        scope,
        place: root,
        reader: &reader,
        around,
        root: leftover.root,
        origin,
        patterns: &patterns_of(scope),
    };
    let now = judge.again(leftover).ok_or(FileError::Changed)?;
    if (now.kind, &now.seen) == (leftover.kind, &leftover.seen) { Ok(()) } else { Err(FileError::Changed) }
}

fn reader<'a>(
    scope: &'a Scope,
    known: &'a Known,
    root: &'a LibraryRoot,
    limit: SystemTime,
    volume: u64,
    is_cancelled: &'a (dyn Fn() -> bool + Sync),
    count: &'a AtomicUsize,
) -> Reader<'a> {
    Reader {
        root: root.path(),
        volume,
        kind: scope.library.kind,
        skipped: &scope.settings.scan.skipped_folders,
        known,
        limit,
        is_cancelled,
        count,
        links: Mutex::default(),
    }
}

/// A library folder with all that is in it.
struct Tree {
    scope: Scope,
    id: RootId,
    root: LibraryRoot,
    volume: u64,
    content: Folder,
}

fn find(core: &Core, libraries: &[LibraryId], look: &Look) -> crate::Result<Option<Leftovers>> {
    let is_cancelled = || look.0.is_cancelled.load(Ordering::Relaxed) || core.jobs.is_closed();
    let limit = look.0.now.checked_sub(RECENT).unwrap_or(SystemTime::UNIX_EPOCH);
    let known = Known::read(core)?;
    let offline = core.store.offline_roots()?;
    let pool = rayon::ThreadPoolBuilder::new().num_threads(THREADS).build().map_err(|error| {
        tracing::error!(%error, "no threads to look for leftovers");
        Error::Internal
    })?;
    let mut result = Leftovers::default();
    let (mut trees, mut links) = (Vec::new(), BTreeSet::new());
    for library in &known.libraries {
        if !libraries.contains(&library.id) || library.kind == LibraryKind::Music {
            continue;
        }
        let scope = Scope::load(&core.store, library.id)?;
        for stored in &library.roots {
            let is_there = !offline.contains(&stored.id) && !is_away(&known, library.kind, &stored.path);
            let opened = if is_there { LibraryRoot::open(&stored.path).ok() } else { None };
            let opened = opened.and_then(|root| Some((volume(&root.path().metadata().ok()?), root)));
            let Some((volume, root)) = opened else {
                result.away.push(stored.path.clone());
                continue;
            };
            let reader = reader(&scope, &known, &root, limit, volume, &is_cancelled, &look.0.folders);
            let content = pool.install(|| reader.read(Path::new(""), None, None));
            links.extend(reader.links.into_inner().unwrap_or_else(PoisonError::into_inner));
            if is_cancelled() {
                return Ok(None);
            }
            // It may have gone away meanwhile.
            let is_same = root.path().metadata().is_ok_and(|now| mm_files::volume(&now) == volume);
            if !is_same || is_away(&known, library.kind, &stored.path) {
                result.away.push(stored.path.clone());
                continue;
            }
            if pool.install(|| is_incomplete(&known, stored.id, root.path(), &content)) {
                result.incomplete.push(stored.path.clone());
                continue;
            }
            trees.push(Tree { scope: scope.clone(), id: stored.id, root, volume, content });
        }
    }
    for Tree { scope, id, root, volume, content } in &trees {
        let origin = Arc::new(Origin { links: links.clone(), limit, volume: *volume });
        let reader = reader(scope, &known, root, limit, *volume, &is_cancelled, &look.0.folders);
        let patterns = patterns_of(scope);
        let around = Around::default();
        let judge = Judge {
            core,
            scope,
            place: root,
            reader: &reader,
            around: &around,
            root: *id,
            origin: &origin,
            patterns: &patterns,
        };
        result.found.extend(judge.all(content));
    }
    result.found.sort_by_key(|leftover| leftover.kind);
    Ok((!is_cancelled()).then_some(result))
}

/// Whether most of the videos that the library knows are gone from the folder, or all: more likely a part of a drive is
/// away than that the user deleted them.
fn is_incomplete(known: &Known, id: RootId, root: &Path, content: &Folder) -> bool {
    let mut there = HashSet::new();
    collect(root, content, &mut there);
    let videos: Vec<PathBuf> = known.videos_of(id).map(Entry::place).collect();
    // Discs and what is in closed folders was not read.
    let is_gone = |place: &&PathBuf| !there.contains(&path_key(place)) && !place.exists();
    let gone = videos.par_iter().filter(is_gone).count();
    gone > 0 && (gone == videos.len() || gone >= MANY && gone * 2 > videos.len())
}

fn collect(root: &Path, folder: &Folder, files: &mut HashSet<String>) {
    files.extend(
        folder.files.iter().filter(|file| file.kind == Type::Video).map(|file| path_key(&root.join(&file.path))),
    );
    folder.folders.iter().for_each(|child| collect(root, child, files));
}

/// Whether the folder cannot be read, or is empty although the library knows files, as when a drive is not mounted.
fn is_away(known: &Known, kind: LibraryKind, root: &Path) -> bool {
    let (Ok(is_empty), Ok(real)) = (looks_empty(root, kind), root.canonicalize()) else { return true };
    is_empty && known.at_or_below(&path_key(&real)).next().is_some()
}
