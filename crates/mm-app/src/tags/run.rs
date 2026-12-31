//! The jobs that write tags and bring the old ones back, one file at a time.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mm_domain::ids::{AlbumId, ItemRef, RootId};
use mm_domain::jobs::{ErrorCode, ItemError};
use mm_domain::library::Library;
use mm_files::{FileError, LibraryRoot, TagWriteError};

use super::journal::{self, Entry, Run, State};
use super::reread::read_again;
use super::{TagRunId, TagWrite, TagWrites, code, folder_of, music_libraries, open_root, recover};
use crate::app::{Core, now};
use crate::error::io_code;
use crate::jobs::{JobContext, Stop};
use crate::{ScanFolder, scan};

pub fn write(core: &Arc<Core>, writes: &TagWrites, job: &JobContext) -> Result<(), Stop> {
    let mut run = None;
    let mut touched = BTreeSet::new();
    let label = |file: &TagWrite| file.path.display().to_string();
    let labels = writes.files.iter().map(label).collect();
    let result = each(labels, job, |index| write_file(core, writes, &writes.files[index], &mut run, &mut touched, job));
    finish_open(core, run.as_ref());
    if let Some(run) = run.filter(|run| run.entries.is_empty())
        && let Err(error) = journal::remove(&core.folder, run.id)
    {
        tracing::warn!(%error, "a folder for old tags stays, although nothing was written");
    }
    start_scans(core, touched);
    result
}

pub fn restore(core: &Arc<Core>, id: TagRunId, job: &JobContext) -> Result<(), Stop> {
    let mut run = Run::load(&core.folder, id).map_err(|error| Stop::failed("", io_code(&error)))?;
    let mut touched = BTreeSet::new();
    let labels = run.entries.iter().map(|entry| entry.path.display().to_string()).collect();
    let result = each(labels, job, |index| {
        if run.entries[index].is_restored { Ok(()) } else { restore_file(core, &mut run, index, &mut touched, job) }
    });
    finish_open(core, Some(&run));
    start_scans(core, touched);
    result
}

/// A file whose write or restore has no end is looked after as soon as this job is over, or its drive is back.
fn finish_open(core: &Arc<Core>, run: Option<&Run>) {
    if run.is_some_and(Run::has_open) {
        recover::start(core);
    }
}

/// Folders with changed files.
pub type Touched = BTreeSet<(mm_domain::ids::LibraryId, PathBuf)>;

/// So that the library shows what is in the files now, whether the job came to its end or not.
pub fn start_scans(core: &Arc<Core>, touched: Touched) {
    for (library, path) in touched {
        scan::start_folders_quietly(core, library, vec![ScanFolder { path, is_loose: true }]);
    }
}

fn each(labels: Vec<String>, job: &JobContext, mut work: impl FnMut(usize) -> Result<(), Stop>) -> Result<(), Stop> {
    job.set_progress(0, u32::try_from(labels.len()).ok(), String::new);
    for (index, label) in labels.into_iter().enumerate() {
        job.check()?;
        job.set_current(|| label.clone());
        // A panic is reported.
        job.guard(&label, || work(index)).transpose()?;
        job.advance(|| label);
    }
    Ok(())
}

fn write_file(
    core: &Core,
    writes: &TagWrites,
    file: &TagWrite,
    run: &mut Option<Run>,
    touched: &mut Touched,
    job: &JobContext,
) -> Result<(), Stop> {
    let _changes = core.change_items();
    let label = file.path.display().to_string();
    let report = |code| job.report(ItemError { item: Some(ItemRef::Album(writes.album)), label: label.clone(), code });
    // The user may have changed that while the job waited.
    if !core.settings()?.write_mp3_tags {
        return Err(Stop::failed("", ErrorCode::TagsNotAllowed));
    }
    let library = music_libraries(core)?.into_iter().find(|library| library.id == writes.library);
    let library = library.ok_or_else(|| Stop::failed("", ErrorCode::NotFound))?;
    let root = match open_root(core, &library, file.root)? {
        Ok(root) => root,
        Err(why) => {
            report(why);
            return Ok(());
        }
    };
    let Some(root_path) = library.roots.iter().find(|root| root.id == file.root).map(|root| root.path.clone()) else {
        return Ok(());
    };

    // Before anything happens to the file, the record says so.
    let unsaved = |error: std::io::Error| Stop::failed(&label, io_code(&error));
    let run = match run {
        Some(run) => run,
        None => run.insert(new_run(writes).create(&core.folder).map_err(unsaved)?),
    };
    let entry = Entry {
        number: run.entries.last().map_or(0, |entry| entry.number + 1),
        file: file.file,
        root: file.root,
        root_path: root_path.clone(),
        path: file.path.clone(),
        before: file.tags.clone(),
        state: State::Open,
        is_restored: false,
    };
    let backup = run.backup(&core.folder, &entry);
    run.entries.push(entry);
    run.save(&core.folder).map_err(unsaved)?;

    let mut result = core.write_tags(&root, &file.path, &file.preview, &backup, job.cancel_flag());
    let mut state = State::Done;
    let mut is_begun = true;
    match &result {
        Err(TagWriteError::LeftBeside(place)) => {
            tracing::error!(place = %place.display(), "a song lost its name and lies beside it");
            (state, result) = put_in_place(core, &root, &file.path, &backup, result);
        }
        // At best the old tags are back, and nothing was written.
        Err(TagWriteError::HalfWritten) => (state, _) = put_in_place(core, &root, &file.path, &backup, Ok(())),
        // Only a write that has not begun leaves no old tags.
        Err(_) if backup.try_exists().is_ok_and(|exists| !exists) => {
            is_begun = false;
            run.entries.pop();
        }
        _ => {}
    }
    if let Some(entry) = run.entries.last_mut().filter(|_| is_begun) {
        entry.state = state;
        let place = Place { library: &library, root: file.root, root_path: &root_path, path: file.path.clone() };
        read_again(core, &place)?;
        touched.insert((library.id, place.folder()));
    }
    run.save(&core.folder).map_err(unsaved)?;
    match result {
        Err(TagWriteError::Cancelled) => return Err(Stop::Cancelled),
        Err(error) => {
            tracing::warn!(%error, path = %file.path.display(), "the tags were not written");
            job.report(failed(&error, state, writes.album, label));
        }
        Ok(()) => job.items_changed(library.id),
    }
    Ok(())
}

fn new_run(writes: &TagWrites) -> Run {
    Run {
        id: TagRunId::default(),
        time: now(),
        library: writes.library,
        album: writes.album,
        title: writes.title.clone(),
        artist: writes.artist.clone(),
        entries: Vec::new(),
    }
}

/// Right after the drive failed. When it does not work, `recover` tries again later.
fn put_in_place(
    core: &Core,
    root: &LibraryRoot,
    path: &Path,
    backup: &Path,
    result: Result<(), TagWriteError>,
) -> (State, Result<(), TagWriteError>) {
    match core.recover_tags(root, path, backup) {
        Ok(true) => (State::Done, Ok(())),
        // Somebody else's file has the name now, and the copy stays beside it.
        Ok(false) => (State::Done, result),
        Err(error) => {
            tracing::error!(%error, path = %path.display(), "a song is not whole for now");
            (State::Open, result)
        }
    }
}

fn restore_file(core: &Core, run: &mut Run, index: usize, touched: &mut Touched, job: &JobContext) -> Result<(), Stop> {
    let _changes = core.change_items();
    let album = run.album;
    let entry = run.entries[index].clone();
    let label = entry.path.display().to_string();
    let backup = run.backup(&core.folder, &entry);
    let libraries = music_libraries(core)?;
    // Where the app has moved it goes first; the record knows it when the database is an older one.
    let places: Vec<_> = current(core, &libraries, &entry)?.into_iter().chain(recorded(&libraries, &entry)).collect();

    let unsaved = |error: std::io::Error| Stop::failed(&label, io_code(&error));
    run.entries[index].state = State::Open;
    run.save(&core.folder).map_err(unsaved)?;
    let mut state = entry.state;
    let mut failure = TagWriteError::File(FileError::NotFound);
    let mut is_restored = false;
    for place in &places {
        let root = match open_root(core, place.library, place.root)? {
            Ok(root) => root,
            Err(why) => {
                tracing::warn!(?why, path = %place.path.display(), "no old tags for a file on a drive that is away");
                continue;
            }
        };
        let mut result = core.restore_tags(&root, &place.path, &backup, job.cancel_flag());
        if let Err(TagWriteError::LeftBeside(beside)) = &result {
            tracing::error!(place = %beside.display(), "a song lost its name and lies beside it");
            (state, result) = put_in_place(core, &root, &place.path, &backup, result);
        } else if let Err(TagWriteError::HalfWritten) = &result {
            (state, result) = put_in_place(core, &root, &place.path, &backup, result);
        } else if result.is_ok() {
            state = State::Done;
        }
        match result {
            Ok(()) => {
                is_restored = true;
                read_again(core, place)?;
                touched.insert((place.library.id, place.folder()));
                job.items_changed(place.library.id);
                break;
            }
            // It may be another file.
            Err(TagWriteError::File(FileError::Changed)) => failure = TagWriteError::File(FileError::Changed),
            Err(TagWriteError::File(FileError::NotFound)) => {}
            Err(error) => {
                failure = error;
                break;
            }
        }
    }
    (run.entries[index].state, run.entries[index].is_restored) = (state, is_restored);
    run.save(&core.folder).map_err(unsaved)?;
    if is_restored {
        return Ok(());
    }
    if matches!(failure, TagWriteError::Cancelled) {
        return Err(Stop::Cancelled);
    }
    tracing::warn!(error = %failure, path = %entry.path.display(), "the old tags were not put back");
    job.report(failed(&failure, state, album, label));
    Ok(())
}

/// Somebody else's file can have the name of a song that lies beside it. Then the app puts nothing in place any more.
fn failed(error: &TagWriteError, state: State, album: AlbumId, file: String) -> ItemError {
    let (label, code) = match error {
        TagWriteError::LeftBeside(copy) if state == State::Done => (copy.display().to_string(), ErrorCode::CopyBeside),
        _ => (file, code(error)),
    };
    ItemError { item: Some(ItemRef::Album(album)), label, code }
}

/// Where a file of the record may be.
#[derive(Clone, PartialEq)]
pub struct Place<'a> {
    pub library: &'a Library,
    pub root: RootId,
    pub root_path: &'a Path,
    /// Relative to the root.
    pub path: PathBuf,
}

impl Place<'_> {
    pub fn folder(&self) -> PathBuf {
        self.root_path.join(folder_of(&self.path))
    }
}

/// Where the record says it was. `None` when no library has the folder any more: the app touches nothing outside of them.
pub fn recorded<'a>(libraries: &'a [Library], entry: &Entry) -> Option<Place<'a>> {
    let mut roots = libraries.iter().flat_map(|library| library.roots.iter().map(move |root| (library, root)));
    let same_path = roots.clone().find(|(_, root)| root.path == entry.root_path);
    // The folder of a library can get another path, such as that of another mount point.
    let (library, root) = same_path.or_else(|| roots.find(|(_, root)| root.id == entry.root))?;
    Some(Place { library, root: root.id, root_path: &root.path, path: entry.path.clone() })
}

/// Where the library knows it now.
pub fn current<'a>(core: &Core, libraries: &'a [Library], entry: &Entry) -> mm_store::Result<Option<Place<'a>>> {
    let Some(file) = core.store.file_path(entry.file)? else { return Ok(None) };
    let mut roots = libraries.iter().flat_map(|library| library.roots.iter().map(move |root| (library, root)));
    Ok(roots.find_map(|(library, root)| {
        let path = file.strip_prefix(&root.path).ok()?.to_owned();
        Some(Place { library, root: root.id, root_path: &root.path, path })
    }))
}
