use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};
use std::thread;
use std::time::Duration;

use mm_domain::files::MediaFile;
use mm_domain::ids::{ItemRef, LibraryId, MovieId, RenameOperationId, RenameRunId, RootId, Timestamp};
use mm_domain::jobs::ErrorCode;
use mm_domain::movies::MovieLayout;
use mm_domain::rename::{JournaledOperation, RenamePlan, RenameRunState};
use mm_files::{
    FileError, ItemOutcome, ItemState, JournalError, LibraryRoot, RenameObserver, execute_rename, undo_rename,
};
use mm_parser::find_stacks;
use mm_store::Store;
use rayon::prelude::*;

use super::check::{Now, compare_with_disk, owners, refusal};
use super::leftovers::Undone;
use super::preview;
use crate::app::{Core, now};
use crate::items::{Scope, label_of, problem, videos};
use crate::jobs::{JobContext, Stop};
use crate::scan;

/// Long enough for a waiting call to get its turn between two items.
const PAUSE: Duration = Duration::from_micros(100);

pub fn rename(core: &Arc<Core>, library: LibraryId, mut plan: RenamePlan, job: &JobContext) -> Result<(), Stop> {
    let scope = Scope::load(&core.store, library)?;
    let roots: HashMap<_, _> = scope.library.roots.iter().map(|root| (root.id, root.path.clone())).collect();
    // Before the new plan, so that what changes while it is made is noticed too.
    let prints = plan.items.par_iter().map(|item| {
        let now = Now::load(&core.store, owners(item))?;
        Ok((item.item, now.map(|now| now.print)))
    });
    let prints: HashMap<_, _> = prints.collect::<mm_store::Result<_>>()?;
    let fresh = preview(&core.store, &scope, plan.asked.clone()).map_err(|error| {
        tracing::error!(%error, "no new plan to compare with");
        Stop::failed("", ErrorCode::Internal)
    })?;
    let fresh: HashMap<_, _> = fresh.items.iter().map(|item| (item.item, item)).collect();
    job.set_progress(0, u32::try_from(plan.items.len()).ok(), String::new);
    let mut ready = Vec::new();
    for item in std::mem::take(&mut plan.items) {
        job.check()?;
        if let Some(code) = refusal(&item, fresh.get(&item.item).copied()) {
            let label = label_of(&core.store, item.item);
            job.report(problem(item.item, &label, code));
            job.advance(|| label);
        } else {
            ready.push(item);
        }
    }
    if ready.is_empty() {
        return Ok(());
    }
    plan.items = ready;
    let run = core.store.begin_rename(&plan, now())?;
    let operations = core.store.rename_operations(run)?;
    let mut observer =
        Observer::new(core, job, &roots, roots.keys().map(|root| (*root, library)).collect(), Way::There(prints));
    execute_rename(&operations, &roots, &mut observer, job.cancel_flag());
    observer.finish()?;
    // Every mark is in the journal, also after a cancel.
    core.store.set_rename_run_state(run, RenameRunState::Finished)?;
    job.check()
}

pub fn undo(core: &Arc<Core>, run: RenameRunId, job: &JobContext) -> Result<(), Stop> {
    let known = core.store.rename_runs()?.into_iter().find(|known| known.id == run);
    let known = known.ok_or_else(|| Stop::failed("", ErrorCode::NotFound))?;
    let operations = core.store.rename_operations(run)?;
    let mut roots = HashMap::new();
    let mut libraries = HashMap::new();
    for library in core.store.libraries()? {
        for root in library.roots {
            libraries.insert(root.id, library.id);
            roots.insert(root.id, root.path);
        }
    }
    let is_interrupted = matches!(known.state, RenameRunState::Open | RenameRunState::Kept);
    job.set_progress(0, Some(known.item_count), String::new);
    let mut observer =
        Observer::new(core, job, &roots, libraries, Way::Back { started: known.started, operations: &operations });
    if is_interrupted {
        // A scan may have found files under names the journal does not know of.
        let touched = operations.iter().filter_map(|operation| observer.libraries.get(&operation.root_id));
        observer.to_scan = touched.copied().collect();
    }
    undo_rename(&operations, &roots, is_interrupted, &mut observer, job.cancel_flag());
    let is_complete = observer.finish()?;
    job.check()?;
    if is_complete {
        core.store.set_rename_run_state(run, RenameRunState::Undone)?;
    }
    Ok(())
}

/// What the observer needs to know for one direction.
enum Way<'a> {
    /// What the names of each item were planned from.
    There(HashMap<ItemRef, Option<u64>>),
    Back {
        started: Timestamp,
        operations: &'a [JournaledOperation],
    },
}

/// Keeps journal and library in step with the disk.
struct Observer<'a> {
    core: &'a Arc<Core>,
    job: &'a JobContext,
    roots: &'a HashMap<RootId, PathBuf>,
    libraries: HashMap<RootId, LibraryId>,
    way: Way<'a>,
    /// Files of the item in work, before anything happens.
    files: Vec<MediaFile>,
    /// Held while an item is in work, so that nobody writes to its old paths.
    changes: Option<MutexGuard<'a, ()>>,
    movies: Vec<MovieId>,
    to_scan: HashSet<LibraryId>,
    has_failures: bool,
}

impl<'a> Observer<'a> {
    fn new(
        core: &'a Arc<Core>,
        job: &'a JobContext,
        roots: &'a HashMap<RootId, PathBuf>,
        libraries: HashMap<RootId, LibraryId>,
        way: Way<'a>,
    ) -> Self {
        Self {
            core,
            job,
            roots,
            libraries,
            way,
            files: Vec::new(),
            changes: None,
            movies: Vec::new(),
            to_scan: HashSet::new(),
            has_failures: false,
        }
    }

    /// Whether everything went well.
    fn finish(mut self) -> mm_store::Result<bool> {
        self.changes = None;
        let changes = self.core.change_items();
        update_layouts(&self.core.store, &self.movies)?;
        drop(changes);
        for library in self.to_scan {
            scan::start(self.core, library);
        }
        Ok(!self.has_failures)
    }

    /// Whether files of an undone item stayed under their new names.
    fn bring_along(&self, outcome: &ItemOutcome) -> mm_store::Result<bool> {
        let Way::Back { started, operations } = &self.way else { return Ok(false) };
        let is_same =
            |operation: &&JournaledOperation| (operation.item, operation.root_id) == (outcome.item, outcome.root_id);
        let operations: Vec<_> = operations.iter().filter(is_same).cloned().collect();
        let owners = operations.iter().take(1).flat_map(|first| std::iter::once(&first.item).chain(&first.also));
        let Some(now) = Now::load(&self.core.store, owners)? else { return Ok(false) };
        let Some(Ok(root)) = self.roots.get(&outcome.root_id).map(|root| LibraryRoot::open(root)) else {
            return Ok(false);
        };
        let undone = Undone {
            root: &root,
            root_id: outcome.root_id,
            renamed: *started,
            operations: &operations,
            before: &self.files,
            now: &now.files,
        };
        undone.bring_along(&self.core.store)
    }
}

impl RenameObserver for Observer<'_> {
    fn start(&mut self, first: &JournaledOperation) -> Result<(), FileError> {
        self.changes = None;
        self.changes = Some(self.core.change_items());
        let owners = std::iter::once(&first.item).chain(&first.also);
        let now = Now::load(&self.core.store, owners).map_err(|error| FileError::Journal(error.into()))?;
        self.files = now.as_ref().map_or_default(|now| now.files.clone());
        if let Way::There(prints) = &self.way {
            let root = self.roots.get(&first.root_id).ok_or(FileError::NotFound)?;
            let now = now.ok_or(FileError::NotFound)?;
            if prints.get(&first.item) != Some(&Some(now.print)) {
                return Err(FileError::Changed);
            }
            compare_with_disk(root, &now.files)?;
        }
        Ok(())
    }

    fn before(&mut self, _: RenameOperationId) -> Result<(), JournalError> {
        Ok(())
    }

    fn after(&mut self, operation: RenameOperationId, is_done: bool) -> Result<(), JournalError> {
        Ok(self.core.store.note_rename_operation(operation, is_done)?)
    }

    fn item(&mut self, outcome: &ItemOutcome) {
        let store = &self.core.store;
        let label = label_of(store, outcome.item);
        for failure in &outcome.failures {
            tracing::warn!(error = %failure.error, path = %failure.path.display(), "not renamed");
        }
        if let Some(failure) = outcome.failures.first() {
            self.has_failures = true;
            self.job.report(problem(outcome.item, &label, failure.error.code()));
        }
        let library = self.libraries.get(&outcome.root_id).copied();
        if outcome.state == ItemState::Partial {
            self.to_scan.extend(library);
        }
        if let (ItemRef::Movie(id), true) = (outcome.item, outcome.state != ItemState::Unchanged) {
            if let Err(error) = update_folder(store, id) {
                tracing::error!(%error, "the new folder of a movie cannot be stored");
                self.to_scan.extend(library);
            }
            self.movies.push(id);
        }
        if outcome.state == ItemState::Done {
            match self.bring_along(outcome) {
                Ok(false) => {}
                Ok(true) => self.job.report(problem(outcome.item, &label, ErrorCode::OthersLeft)),
                Err(error) => {
                    tracing::error!(%error, "the paths of newer files cannot be stored");
                    self.to_scan.extend(library);
                }
            }
        }
        if let Some(library) = library {
            self.job.items_changed(library);
        }
        self.job.advance(|| label);
        self.changes = None;
        thread::sleep(PAUSE);
    }
}

/// The files know where they are; the folder of a movie follows when they moved one by one.
fn update_folder(store: &Store, id: MovieId) -> mm_store::Result<()> {
    let Some(mut movie) = store.movie(id)? else { return Ok(()) };
    let Some(folder) = folder_of(&movie.files) else { return Ok(()) };
    if folder != movie.folder {
        movie.folder = folder;
        store.save_movies(&[movie])?;
    }
    Ok(())
}

/// As a scan sees it: the folder of the first part, or the one around folders that are only called `CD1` and `CD2`.
fn folder_of(files: &[MediaFile]) -> Option<PathBuf> {
    let mut videos: Vec<_> = videos(files).collect();
    videos.sort_by_key(|video| (video.part, &video.path));
    let mut folders: Vec<&Path> = videos.iter().filter_map(|video| video.path.parent()).collect();
    folders.dedup();
    let first = *folders.first()?;
    let around = first.parent().filter(|around| {
        folders.len() > 1
            && !around.as_os_str().is_empty()
            && folders.iter().all(|folder| folder.parent() == Some(around))
    });
    let is_marker = || {
        // The parser wants something before the marker.
        let names = folders.iter().filter_map(|folder| folder.file_name()?.to_str());
        let names: Vec<_> = names.map(|name| format!(" {name}")).collect();
        let stacks = find_stacks(&names.iter().map(String::as_str).collect::<Vec<_>>());
        matches!(&stacks[..], [stack] if stack.name.trim().is_empty() && stack.members.len() == names.len())
    };
    Some(around.filter(|_| is_marker()).unwrap_or(first).to_owned())
}

/// A movie that got a folder of its own, or shares one now, uses other names for its files.
fn update_layouts(store: &Store, movies: &[MovieId]) -> mm_store::Result<()> {
    let mut owners: HashMap<LibraryId, HashMap<(RootId, PathBuf), HashSet<ItemRef>>> = HashMap::new();
    for id in movies {
        let Some(mut movie) = store.movie(*id)? else { continue };
        if !matches!(movie.layout, MovieLayout::OwnFolder | MovieLayout::SharedFolder) {
            continue;
        }
        if let std::collections::hash_map::Entry::Vacant(entry) = owners.entry(movie.library_id) {
            let mut folders: HashMap<_, HashSet<ItemRef>> = HashMap::new();
            for file in store.known_files(movie.library_id)?.into_iter().filter(|file| !file.missing) {
                let folder = file.path.parent().unwrap_or(Path::new("")).to_owned();
                folders.entry((file.root_id, folder)).or_default().extend(file.owners);
            }
            entry.insert(folders);
        }
        let folder = (movie.root_id, movie.folder.clone());
        let is_alone = owners[&movie.library_id].get(&folder).is_none_or(|owners| owners.len() == 1);
        let layout = if is_alone && !movie.folder.as_os_str().is_empty() {
            MovieLayout::OwnFolder
        } else {
            MovieLayout::SharedFolder
        };
        if layout != movie.layout {
            movie.layout = layout;
            store.save_movies(&[movie])?;
        }
    }
    Ok(())
}
