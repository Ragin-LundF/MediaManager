use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};
use std::thread;
use std::time::Duration;

use mm_domain::files::MediaFile;
use mm_domain::ids::{ItemRef, LibraryId, MediaFileId, MovieId, RenameOperationId, RenameRunId, RootId, Timestamp};
use mm_domain::jobs::{ErrorCode, ItemError};
use mm_domain::library::Library;
use mm_domain::movies::MovieLayout;
use mm_domain::music::Artist;
use mm_domain::rename::{JournaledOperation, RenameOperation, RenamePlan, RenameRunState, missing_files};
use mm_files::{
    FileError, ItemOutcome, ItemState, JournalError, LibraryRoot, RenameObserver, execute_rename, settle_detours,
    undo_rename,
};
use mm_naming::names::versions;
use mm_parser::find_stacks;
use mm_store::{FileBefore, Store};
use rayon::prelude::*;

use super::before;
use super::check::{Now, compare_with_disk, owners, refusal};
use super::leftovers::Undone;
use super::{preview, unwanted};
use crate::app::{Core, now};
use crate::commands::{After, follow};
use crate::items::{Scope, label_of, problem, videos};
use crate::jobs::{JobContext, Stop};
use crate::record::Moves;
use crate::{Error, FileChangeKind, scan};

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
    let fresh = preview(&core.store, &scope, plan.asked.clone(), plan.keeps_unwanted).map_err(|error| {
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
    let mut observer = Observer::new(
        core,
        job,
        &roots,
        &operations,
        roots.keys().map(|root| (*root, library)).collect(),
        Way::There(prints),
    );
    execute_rename(&operations, &roots, &mut observer, job.cancel_flag());
    announce(core, &operations, &roots);
    let renamed = std::mem::take(&mut observer.renamed);
    observer.finish()?;
    // Every mark is in the journal, also after a cancel.
    core.store.set_rename_run_state(run, RenameRunState::Finished)?;
    job.check()?;
    Ok(follow(core, library, &renamed, After::Rename)?)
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
    drop_offline(&mut roots, &operations);
    let is_interrupted = matches!(known.state, RenameRunState::Open | RenameRunState::Kept);
    job.set_progress(0, Some(known.item_count), String::new);
    let folders = core.store.folders_before_rename(run)?;
    let mut files = core.store.files_before_rename(run)?;
    before::follow(&mut files, &operations);
    let way = Way::Back { started: known.started, operations: &operations, folders, files };
    let mut observer = Observer::new(core, job, &roots, &operations, libraries, way);
    if is_interrupted {
        // A scan may have found files under names the journal does not know of.
        let touched = operations.iter().filter_map(|operation| observer.libraries.get(&operation.root_id));
        observer.to_scan = touched.copied().collect();
    }
    undo_rename(&operations, &roots, is_interrupted, &mut observer, job.cancel_flag());
    announce(core, &operations, &roots);
    let is_complete = observer.finish()?;
    for names in missing_names(&core.store.rename_operations(run)?) {
        job.report(ItemError { item: None, label: names, code: ErrorCode::Missing });
    }
    report_trash(core, run, job)?;
    job.check()?;
    if is_complete {
        core.store.set_rename_run_state(run, RenameRunState::Undone)?;
    }
    Ok(())
}

/// Names what an undo left in the Trash.
fn report_trash(core: &Core, run: RenameRunId, job: &JobContext) -> mm_store::Result<()> {
    const SHOWN: usize = 5;
    let operations = core.store.rename_operations(run)?;
    let trashed =
        operations.iter().filter(|operation| operation.done).filter_map(|operation| match &operation.operation {
            RenameOperation::Trash { path, .. } => Some(path.file_name()?.to_string_lossy().into_owned()),
            _ => None,
        });
    let mut names: Vec<String> = trashed.collect();
    if names.is_empty() {
        return Ok(());
    }
    let more = names.len().saturating_sub(SHOWN);
    names.truncate(SHOWN);
    let mut label = names.join(", ");
    if more > 0 {
        label = format!("{label} (+{more})");
    }
    job.report(ItemError { item: None, label, code: ErrorCode::InTrash });
    Ok(())
}

/// The old, the new and the hidden name of each file that is at none of them.
fn missing_names(operations: &[JournaledOperation]) -> Vec<String> {
    let names = missing_files(operations).into_iter();
    names.map(|names| names.iter().map(|name| name.display().to_string()).collect::<Vec<_>>().join(", ")).collect()
}

/// Leaves an interrupted rename where it is, but no file under a name that hides it. Gives the names of those that are
/// missing.
pub fn keep(core: &Core, run: RenameRunId) -> Result<Vec<String>, Error> {
    let _changes = core.change_items();
    let operations = core.store.rename_operations(run)?;
    let libraries = core.store.libraries()?.into_iter().flat_map(|library| library.roots);
    let mut roots: HashMap<_, _> = libraries.map(|root| (root.id, root.path)).collect();
    drop_offline(&mut roots, &operations);
    // Where the files are that wait under a hidden name.
    let hidden: Vec<_> = operations.iter().filter(|operation| is_hidden(operation, &roots)).collect();
    let settled = settle_detours(&operations, &roots, &mut |operation, is_done| {
        Ok(core.store.note_rename_operation(operation, is_done)?)
    });
    note_settled(core, &roots, &hidden, &core.store.rename_operations(run)?);
    let missing = settled?;
    for operation in missing {
        core.store.note_missing_file(operation)?;
    }
    core.store.set_rename_run_state(run, RenameRunState::Kept)?;
    Ok(missing_names(&core.store.rename_operations(run)?))
}

/// Whether a file waits under a hidden name.
fn is_hidden(operation: &JournaledOperation, roots: &HashMap<RootId, PathBuf>) -> bool {
    match (&operation.operation, roots.get(&operation.root_id)) {
        (RenameOperation::Move { to, .. }, Some(root)) if operation.operation.is_detour() => {
            root.join(to).symlink_metadata().is_ok()
        }
        _ => false,
    }
}

/// `hidden` waited under hidden names; `operations` are those of the journal afterwards.
fn note_settled(
    core: &Core,
    roots: &HashMap<RootId, PathBuf>,
    hidden: &[&JournaledOperation],
    operations: &[JournaledOperation],
) {
    for operation in hidden.iter().filter(|operation| !is_hidden(operation, roots)) {
        let RenameOperation::Move { from, to: waited } = &operation.operation else { continue };
        let has_gone_on = operations.iter().any(|now| now.id == operation.id && now.done);
        let onwards = operations.iter().filter(|now| has_gone_on && now.root_id == operation.root_id);
        let target = onwards.filter(|now| now.done).find_map(|next| match &next.operation {
            RenameOperation::Move { from, to } if from == waited => Some(to),
            _ => None,
        });
        if let Some(root) = roots.get(&operation.root_id) {
            core.note_file(root, target.unwrap_or(from), FileChangeKind::Moved(waited.clone()));
        }
    }
}

/// A drive can be away although its folder is there. Files under a hidden name do not count for a scan, so the names of
/// the journal do.
fn drop_offline(roots: &mut HashMap<RootId, PathBuf>, operations: &[JournaledOperation]) {
    roots.retain(|id, root| {
        let is_there = |path: &PathBuf| root.join(path).symlink_metadata().is_ok();
        let Ok(is_empty) = mm_scan::looks_empty(root, mm_domain::library::LibraryKind::Movies) else { return false };
        !is_empty
            || operations.iter().filter(|operation| operation.root_id == *id).any(|operation| {
                matches!(&operation.operation, RenameOperation::Move { from, to } if is_there(from) || is_there(to))
            })
    });
}

/// Also what was not reached before a cancel; looking at a folder in vain does no harm.
fn announce(core: &Core, operations: &[JournaledOperation], roots: &HashMap<RootId, PathBuf>) {
    for operation in operations {
        if let (RenameOperation::Move { from, to }, Some(root)) = (&operation.operation, roots.get(&operation.root_id))
        {
            core.file_changed(root, from);
            core.file_changed(root, to);
        }
    }
}

/// What the observer needs to know for one direction.
enum Way<'a> {
    /// What the names of each item were planned from.
    There(HashMap<ItemRef, Option<u64>>),
    Back {
        started: Timestamp,
        operations: &'a [JournaledOperation],
        /// Where the movies were before the rename.
        folders: HashMap<MovieId, PathBuf>,
        /// Those that change names in a circle, as they were before, but where the journal has them now.
        files: Vec<FileBefore>,
    },
}

/// Keeps journal and library in step with the disk.
struct Observer<'a> {
    core: &'a Arc<Core>,
    job: &'a JobContext,
    roots: &'a HashMap<RootId, PathBuf>,
    /// Old and new place of each move.
    places: HashMap<RenameOperationId, (&'a Path, &'a Path)>,
    /// Where the files of the item in work are now.
    moves: Moves,
    libraries: HashMap<RootId, LibraryId>,
    way: Way<'a>,
    /// The item in work, and those that are renamed with it.
    owners: Vec<ItemRef>,
    root_id: Option<RootId>,
    /// Their files, before anything happens.
    files: Vec<MediaFile>,
    /// Videos of the movies in work that were in the folder of their movie.
    home: HashSet<MediaFileId>,
    /// Held while an item is in work, so that nobody writes to its old paths.
    changes: Option<MutexGuard<'a, ()>>,
    movies: Vec<MovieId>,
    /// Libraries with albums that moved.
    music: HashSet<LibraryId>,
    to_scan: HashSet<LibraryId>,
    /// Everything went well with them.
    renamed: Vec<ItemRef>,
    has_failures: bool,
}

impl<'a> Observer<'a> {
    fn new(
        core: &'a Arc<Core>,
        job: &'a JobContext,
        roots: &'a HashMap<RootId, PathBuf>,
        operations: &'a [JournaledOperation],
        libraries: HashMap<RootId, LibraryId>,
        way: Way<'a>,
    ) -> Self {
        let places = operations.iter().filter_map(|operation| match &operation.operation {
            RenameOperation::Move { from, to } => Some((operation.id, (from.as_path(), to.as_path()))),
            _ => None,
        });
        Self {
            core,
            job,
            roots,
            places: places.collect(),
            moves: Moves::default(),
            libraries,
            way,
            owners: Vec::new(),
            root_id: None,
            files: Vec::new(),
            home: HashSet::new(),
            changes: None,
            movies: Vec::new(),
            music: HashSet::new(),
            to_scan: HashSet::new(),
            renamed: Vec::new(),
            has_failures: false,
        }
    }

    /// Whether everything went well.
    fn finish(mut self) -> mm_store::Result<bool> {
        self.changes = None;
        let changes = self.core.change_items();
        let store = &self.core.store;
        update_layouts(store, &self.movies)?;
        let mut placed = Vec::new();
        for library in store.libraries()?.into_iter().filter(|library| self.music.contains(&library.id)) {
            placed.push((scan::place_again(store, &library)?, library));
        }
        drop(changes);
        // A slow drive keeps nobody waiting for the lock.
        let has_unknown = |artists: Option<Vec<Artist>>, library: &Library| {
            artists.is_none_or(|artists| artists.iter().any(|artist| scan::has_unknown_files(library, artist)))
        };
        let unknown =
            placed.into_iter().filter_map(|(artists, library)| has_unknown(artists, &library).then_some(library.id));
        self.to_scan.extend(unknown);
        for library in self.to_scan {
            scan::start(self.core, library);
        }
        Ok(!self.has_failures)
    }

    fn update_folder(&self, id: MovieId) -> mm_store::Result<()> {
        let store = &self.core.store;
        if let Way::Back { folders, operations, .. } = &self.way
            && let Some(mut movie) = store.movie(id)?
            && let Some(folder) = folders.get(&id).cloned().or_else(|| before::home_of(&movie, operations))
        {
            movie.folder = folder;
            if videos(&movie.files).any(|video| movie.is_home(&video.path)) {
                return store.save_movies(&[movie]).map(drop);
            }
        }
        update_folder(store, id, |parts| parts.iter().any(|part| self.home.contains(&part.id)))
    }

    /// Whether files of an undone item stayed under their new names.
    fn bring_along(&self, outcome: &ItemOutcome) -> mm_store::Result<bool> {
        let Way::Back { started, operations, .. } = &self.way else { return Ok(false) };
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
            is_album: matches!(outcome.item, ItemRef::Album(_)),
            renamed: *started,
            operations: &operations,
            before: &self.files,
            now: &now.files,
        };
        undone.bring_along(self.core)
    }
}

impl RenameObserver for Observer<'_> {
    fn start(&mut self, first: &JournaledOperation) -> Result<(), FileError> {
        self.changes = None;
        self.changes = Some(self.core.change_items());
        self.owners = std::iter::once(&first.item).chain(&first.also).copied().collect();
        self.root_id = Some(first.root_id);
        let now = Now::load(&self.core.store, &self.owners).map_err(|error| FileError::Journal(error.into()))?;
        self.files = now.as_ref().map_or_default(|now| now.files.clone());
        self.home.clear();
        if let Way::There(prints) = &self.way {
            for id in movies(&self.owners) {
                let movie = self.core.store.movie(id).map_err(|error| FileError::Journal(error.into()))?;
                let home =
                    movie.iter().flat_map(|movie| videos(&movie.files).filter(|video| movie.is_home(&video.path)));
                self.home.extend(home.map(|video| video.id));
            }
            let root = self.roots.get(&first.root_id).ok_or(FileError::NotFound)?;
            let now = now.ok_or(FileError::NotFound)?;
            if prints.get(&first.item) != Some(&Some(now.print)) {
                return Err(FileError::Changed);
            }
            compare_with_disk(root, &now.files)?;
        }
        Ok(())
    }

    fn trash(&mut self, root: &LibraryRoot, operation: &JournaledOperation) -> Result<(), FileError> {
        let store = &self.core.store;
        let path = unwanted::check(root, operation)?;
        // An app that dies in between leaves a mark for a file that is still there, and the undo sees that.
        store.announce_rename_operation(operation.id).map_err(|error| FileError::Journal(error.into()))?;
        let result = self.core.move_to_trash(root, &path);
        if let Err(error) = store.note_rename_operation(operation.id, result.is_ok()) {
            tracing::error!(%error, "a file in the Trash cannot be noted");
        }
        result
    }

    fn is_known(&self, path: &Path) -> bool {
        let (Way::Back { files, .. }, Some(root_id)) = (&self.way, self.root_id) else { return false };
        self.roots.get(&root_id).is_some_and(|root| before::is_untouched(files, root_id, root, path))
    }

    fn before(&mut self, _: RenameOperationId) -> Result<(), JournalError> {
        Ok(())
    }

    fn after(&mut self, operation: RenameOperationId, is_done: bool) -> Result<(), JournalError> {
        if is_done && let Some((from, to)) = self.places.get(&operation) {
            self.moves.add(from, to);
        }
        Ok(self.core.store.note_rename_operation(operation, is_done)?)
    }

    fn moved_back(&mut self, from: &Path, to: &Path) {
        self.moves.add(from, to);
    }

    fn missing(&mut self, operation: RenameOperationId) -> Result<(), JournalError> {
        Ok(self.core.store.note_missing_file(operation)?)
    }

    fn item(&mut self, outcome: &ItemOutcome) {
        let store = &self.core.store;
        let label = label_of(store, outcome.item);
        for failure in &outcome.failures {
            tracing::warn!(error = %failure.error, path = %failure.path.display(), "not renamed");
        }
        if let Some(failure) = outcome.failures.first() {
            self.has_failures = true;
            let is_renamed = outcome.state == ItemState::Done && matches!(self.way, Way::There(_));
            let code = if is_renamed { ErrorCode::NotTrashed } else { failure.error.code() };
            self.job.report(problem(outcome.item, &label, code));
        }
        if let Some(root) = self.roots.get(&outcome.root_id) {
            for (from, to) in self.moves.take() {
                self.core.note_file(root, &to, FileChangeKind::Moved(from));
            }
        }
        let library = self.libraries.get(&outcome.root_id).copied();
        if outcome.state == ItemState::Partial {
            self.to_scan.extend(library);
        }
        let changed = if outcome.state == ItemState::Unchanged { &[][..] } else { &self.owners };
        let changed_albums: Vec<_> =
            changed.iter().filter_map(|item| if let ItemRef::Album(id) = item { Some(*id) } else { None }).collect();
        for id in movies(changed) {
            if let Err(error) = self.update_folder(id) {
                tracing::error!(%error, "the new folder of a movie cannot be stored");
                self.to_scan.extend(library);
            }
            self.movies.push(id);
        }
        if changed.iter().any(|item| matches!(item, ItemRef::Album(_) | ItemRef::Artist(_))) {
            self.music.extend(library);
        }
        if outcome.state == ItemState::Done && outcome.failures.is_empty() {
            self.renamed.extend(&self.owners);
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
        for item in changed_albums {
            if let Err(error) = scan::place_lyrics(store, item) {
                tracing::error!(%error, "the lyrics of an album cannot be stored");
                self.has_failures = true;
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

fn movies(items: &[ItemRef]) -> impl Iterator<Item = MovieId> {
    items.iter().filter_map(|item| if let ItemRef::Movie(id) = item { Some(*id) } else { None })
}

/// The files know where they are; the folder of a movie follows its videos. Those of a merged movie can lie in several
/// folders: it stays where it was as long as a version is there, or else goes with the ones for which `is_own` holds.
fn update_folder(store: &Store, id: MovieId, is_own: impl Fn(&[&MediaFile]) -> bool) -> mm_store::Result<()> {
    let Some(mut movie) = store.movie(id)? else { return Ok(()) };
    let present: Vec<_> = videos(&movie.files).collect();
    let versions = versions(&present);
    let folder = |parts: &Vec<&MediaFile>| folder_of(parts.iter().copied());
    if versions.iter().any(|parts| folder(parts).as_ref() == Some(&movie.folder)) {
        return Ok(());
    }
    let own = versions.iter().find(|parts| is_own(parts)).or(versions.first());
    let Some(folder) = own.and_then(folder) else { return Ok(()) };
    movie.folder = folder;
    store.save_movies(&[movie])?;
    Ok(())
}

/// As a scan sees it: the folder of the first part, or the one around folders that are only called `CD1` and `CD2`.
pub(crate) fn folder_of<'a>(videos: impl Iterator<Item = &'a MediaFile>) -> Option<PathBuf> {
    let mut videos: Vec<_> = videos.collect();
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
