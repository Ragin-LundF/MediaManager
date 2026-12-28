use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};
use std::thread;
use std::time::Duration;

use mm_domain::ids::{ItemRef, LibraryId, MovieId, RenameOperationId, RenameRunId, RootId};
use mm_domain::jobs::ErrorCode;
use mm_domain::movies::MovieLayout;
use mm_domain::rename::{RenamePlan, RenameRunState};
use mm_files::{ItemOutcome, ItemState, JournalError, RenameObserver, execute_rename, undo_rename};
use mm_store::Store;

use super::check::refusal;
use crate::app::{Core, now};
use crate::items::{Scope, label_of, problem, videos};
use crate::jobs::{JobContext, Stop};
use crate::scan;

/// Long enough for a waiting call to get its turn between two items.
const PAUSE: Duration = Duration::from_micros(100);

pub fn rename(core: &Arc<Core>, library: LibraryId, mut plan: RenamePlan, job: &JobContext) -> Result<(), Stop> {
    let scope = Scope::load(&core.store, library)?;
    let roots: HashMap<_, _> = scope.library.roots.iter().map(|root| (root.id, root.path.clone())).collect();
    job.set_progress(0, u32::try_from(plan.items.len()).ok(), String::new);
    let mut ready = Vec::new();
    for item in plan.items {
        job.check()?;
        if let Some(code) = refusal(&core.store, &roots, &item)? {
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
    plan = RenamePlan { items: ready };
    let run = core.store.begin_rename(&plan, now())?;
    let operations = core.store.rename_operations(run)?;
    let mut observer = Observer::new(core, job, roots.keys().map(|root| (*root, library)).collect());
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
    let is_interrupted = known.state == RenameRunState::Open;
    job.set_progress(0, Some(known.item_count), String::new);
    let mut observer = Observer::new(core, job, libraries);
    undo_rename(&operations, &roots, is_interrupted, &mut observer, job.cancel_flag());
    let is_complete = observer.finish()?;
    job.check()?;
    if is_complete {
        core.store.set_rename_run_state(run, RenameRunState::Undone)?;
    }
    Ok(())
}

/// Keeps journal and library in step with the disk.
struct Observer<'a> {
    core: &'a Arc<Core>,
    job: &'a JobContext,
    libraries: HashMap<RootId, LibraryId>,
    /// Held while an item is in work, so that nobody writes to its old paths.
    changes: Option<MutexGuard<'a, ()>>,
    movies: Vec<MovieId>,
    to_scan: HashSet<LibraryId>,
    has_failures: bool,
}

impl<'a> Observer<'a> {
    fn new(core: &'a Arc<Core>, job: &'a JobContext, libraries: HashMap<RootId, LibraryId>) -> Self {
        Self {
            core,
            job,
            libraries,
            changes: Some(core.change_items()),
            movies: Vec::new(),
            to_scan: HashSet::new(),
            has_failures: false,
        }
    }

    /// Whether everything went well.
    fn finish(self) -> mm_store::Result<bool> {
        update_layouts(&self.core.store, &self.movies)?;
        drop(self.changes);
        for library in self.to_scan {
            scan::start(self.core, library);
        }
        Ok(!self.has_failures)
    }
}

impl RenameObserver for Observer<'_> {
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
        if let Some(library) = library {
            self.job.items_changed(library);
        }
        self.job.advance(|| label);
        self.changes = None;
        thread::sleep(PAUSE);
        self.changes = Some(self.core.change_items());
    }
}

/// The files know where they are; the folder of a movie follows when they moved one by one.
fn update_folder(store: &Store, id: MovieId) -> mm_store::Result<()> {
    let Some(mut movie) = store.movie(id)? else { return Ok(()) };
    let mut folders = videos(&movie.files).filter_map(|video| video.path.parent());
    let Some(first) = folders.next() else { return Ok(()) };
    let folder: PathBuf = folders.fold(first.to_owned(), |common, folder| {
        common.ancestors().find(|ancestor| folder.starts_with(ancestor)).unwrap_or(Path::new("")).to_owned()
    });
    if folder != movie.folder {
        movie.folder = folder;
        store.save_movies(&[movie])?;
    }
    Ok(())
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
