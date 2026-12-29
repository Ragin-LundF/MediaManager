//! Reads the folder tree of a root in parallel.

use std::fs::{self, DirEntry, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use mm_domain::files::FileRole;
use mm_domain::ids::Timestamp;
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_parser::classify;
use rayon::prelude::*;
use walkdir::WalkDir;

use crate::folders::Disc;
pub use crate::folders::{File, Folder};
use crate::part::Part;
use crate::result::FileChange;
use crate::snapshot::Snapshot;
use crate::{ScanProgress, ScanRequest, error_code, names};

const DISC_FOLDERS: &[&str] = &["video_ts", "bdmv", "hvdvd_ts"];
/// What lies next to `index.bdmv`.
const BLURAY_FOLDERS: &[&str] = &["stream", "playlist", "clipinf", "backup"];

/// A path that could not be read.
pub struct Problem {
    /// Relative to the root.
    pub path: PathBuf,
    pub code: ErrorCode,
}

pub struct Walker<'a, 's> {
    kind: LibraryKind,
    root: &'a Path,
    /// Folded.
    skipped_folders: Vec<String>,
    /// `None` reads everything.
    part: Option<&'a Part>,
    snapshot: &'a Snapshot<'s>,
    cancel: &'a AtomicBool,
    on_progress: &'a (dyn Fn(ScanProgress<'_>) + Sync),
    folder_count: AtomicU32,
    file_count: AtomicU32,
    problems: Mutex<Vec<Problem>>,
}

pub enum Node {
    Files(Vec<File>),
    Folder(Folder),
}

impl<'a, 's> Walker<'a, 's> {
    pub fn new(
        request: &'a ScanRequest<'_>,
        part: Option<&'a Part>,
        snapshot: &'a Snapshot<'s>,
        cancel: &'a AtomicBool,
        on_progress: &'a (dyn Fn(ScanProgress<'_>) + Sync),
    ) -> Self {
        Self {
            kind: request.kind,
            root: &request.root.path,
            skipped_folders: request.skipped_folders.iter().map(|name| names::folded(name)).collect(),
            part,
            snapshot,
            cancel,
            on_progress,
            folder_count: AtomicU32::new(0),
            file_count: AtomicU32::new(0),
            problems: Mutex::new(Vec::new()),
        }
    }

    pub fn read_root(&self) -> Folder {
        let name = self.root.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let real_root = fs::canonicalize(self.root).unwrap_or_else(|_| self.root.to_owned());
        self.read_folder(PathBuf::new(), name.to_owned(), &[real_root])
    }

    pub fn into_problems(self) -> Vec<Problem> {
        let mut problems = self.problems.into_inner().unwrap_or_else(PoisonError::into_inner);
        problems.sort_by(|a, b| a.path.cmp(&b.path));
        problems
    }

    /// `real_roots`: the root and the targets of all links on the way here.
    fn read_folder(&self, path: PathBuf, name: String, real_roots: &[PathBuf]) -> Folder {
        let mut folder = Folder { path, name, ..Folder::default() };
        if self.is_cancelled() {
            return folder;
        }
        let entries = fs::read_dir(self.root.join(&folder.path)).and_then(Iterator::collect::<io::Result<Vec<_>>>);
        let entries = match entries {
            Ok(entries) => entries,
            Err(error) => {
                self.report(folder.path.clone(), &error);
                return folder;
            }
        };
        if entries.iter().any(|entry| entry.file_name().to_str().is_some_and(names::is_ignore_marker)) {
            return folder;
        }
        let nodes: Vec<Node> =
            entries.par_iter().filter_map(|entry| self.read_entry(&folder.path, entry, real_roots)).collect();
        for node in nodes {
            match node {
                Node::Files(files) => folder.files.extend(files),
                Node::Folder(child) => folder.folders.push(child),
            }
        }
        complete(&mut folder);
        self.count(&folder);
        folder
    }

    fn read_entry(&self, parent: &Path, entry: &DirEntry, real_roots: &[PathBuf]) -> Option<Node> {
        let path = parent.join(entry.file_name());
        let Ok(name) = entry.file_name().into_string() else {
            self.add_problem(path, ErrorCode::InvalidPath);
            return None;
        };
        if names::is_ignored_in(&name, self.kind) {
            return None;
        }
        self.read_named(&path, name, entry, real_roots).unwrap_or_else(|error| {
            self.report(path, &error);
            None
        })
    }

    fn read_named(
        &self,
        path: &Path,
        name: String,
        entry: &DirEntry,
        real_roots: &[PathBuf],
    ) -> io::Result<Option<Node>> {
        let file_type = entry.file_type()?;
        if file_type.is_file() {
            return Ok(Some(Node::Files(vec![self.file(path.to_owned(), name, &entry.metadata()?)])));
        }
        if file_type.is_dir() {
            return self.read_subfolder(path, name, real_roots);
        }
        if !file_type.is_symlink() {
            return Ok(None);
        }
        let target = fs::metadata(entry.path())?;
        if target.is_file() {
            return Ok(Some(Node::Files(vec![self.file(path.to_owned(), name, &target)])));
        }
        if !target.is_dir() {
            return Ok(None);
        }
        // A target inside the root is scanned anyway; one that contains a folder on the way here is a loop.
        let target = fs::canonicalize(entry.path())?;
        if real_roots.iter().any(|root| target.starts_with(root) || root.starts_with(&target)) {
            return Ok(None);
        }
        let mut real_roots = real_roots.to_vec();
        real_roots.push(target);
        self.read_subfolder(path, name, &real_roots)
    }

    pub fn is_skipped(&self, folder: &str) -> bool {
        names::is_ignored_folder_in(folder, self.kind) || self.skipped_folders.contains(&names::folded(folder))
    }

    /// `None` for a folder that is not scanned.
    pub fn read_subfolder(&self, path: &Path, name: String, real_roots: &[PathBuf]) -> io::Result<Option<Node>> {
        if self.is_skipped(&name) {
            return Ok(None);
        }
        if is_disc_folder(&name) {
            return self.read_disc(path, name).map(|files| Some(Node::Files(files)));
        }
        if self.part.is_some_and(|part| !part.reads(path, self.snapshot)) {
            return Ok(None);
        }
        Ok(Some(Node::Folder(self.read_folder(path.to_owned(), name, real_roots))))
    }

    /// A disc as one file, plus the NFO and artwork that media servers put directly into its folder.
    fn read_disc(&self, path: &Path, name: String) -> io::Result<Vec<File>> {
        let mut files = Vec::new();
        let mut size = 0;
        let mut modified = None;
        // Its trailing slash makes the walk follow a link to a disc folder.
        for entry in WalkDir::new(self.root.join(path).join("")) {
            let entry = entry?;
            if !entry.file_type().is_file() || self.is_cancelled() {
                continue;
            }
            let Some(file_name) = entry.file_name().to_str().filter(|name| !names::is_ignored(name)) else {
                continue;
            };
            let metadata = fs::metadata(entry.path())?;
            let role = classify(file_name, LibraryKind::Movies);
            if entry.depth() == 1 && matches!(role, FileRole::Nfo | FileRole::Artwork(_)) {
                files.push(self.file(path.join(file_name), file_name.to_owned(), &metadata));
            } else {
                size += metadata.len();
                modified = modified.max(Some(modified_of(&metadata)));
            }
        }
        if let Some(modified) = modified {
            let change = self.snapshot.change_of(path, size, modified);
            files.push(File { path: path.to_owned(), name, size, modified, change, disc: Disc::Main });
        }
        Ok(files)
    }

    fn file(&self, path: PathBuf, name: String, metadata: &Metadata) -> File {
        let (size, modified) = (metadata.len(), modified_of(metadata));
        let change = self.snapshot.change_of(&path, size, modified);
        File { path, name, size, modified, change, disc: Disc::No }
    }

    fn count(&self, folder: &Folder) {
        let new_files = u32::try_from(folder.files.len()).unwrap_or(u32::MAX);
        let files = self.file_count.fetch_add(new_files, Ordering::Relaxed) + new_files;
        let folders = self.folder_count.fetch_add(1, Ordering::Relaxed) + 1;
        (self.on_progress)(ScanProgress { folders, files, current: &folder.path });
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn report(&self, path: PathBuf, error: &io::Error) {
        tracing::warn!(path = %path.display(), %error, "cannot be read");
        self.add_problem(path, error_code(error));
    }

    fn add_problem(&self, path: PathBuf, code: ErrorCode) {
        self.problems.lock().unwrap_or_else(PoisonError::into_inner).push(Problem { path, code });
    }
}

/// Works out what depends on all files of a folder. Those below it are complete.
pub fn complete(folder: &mut Folder) {
    folder.files.sort_by(|a, b| a.name.cmp(&b.name));
    folder.folders.sort_by(|a, b| a.name.cmp(&b.name));
    folder.has_changes = folder.files.iter().any(|file| !matches!(file.change, FileChange::Unchanged(_)))
        || folder.folders.iter().any(|child| child.has_changes);
    mark_loose_dvd(&mut folder.files);
    mark_loose_bluray(folder);
}

#[must_use]
pub fn is_disc_folder(name: &str) -> bool {
    DISC_FOLDERS.iter().any(|disc| name.eq_ignore_ascii_case(disc))
}

/// Time of the last change as the library stores it.
#[must_use]
pub fn modified_of(metadata: &Metadata) -> Timestamp {
    metadata.modified().map_or(Timestamp(0), timestamp_of)
}

#[must_use]
pub fn timestamp_of(time: SystemTime) -> Timestamp {
    let seconds = |duration: std::time::Duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX);
    Timestamp(match time.duration_since(UNIX_EPOCH) {
        Ok(after) => seconds(after),
        Err(before) => -seconds(before.duration()),
    })
}

/// The files of a DVD without its `VIDEO_TS` folder: one is the video, the others belong to it.
fn mark_loose_dvd(files: &mut [File]) {
    let is_disc_file = |file: &File| {
        let name = file.name.to_ascii_lowercase();
        (name.starts_with("video_ts.") || name.starts_with("vts_"))
            && [".ifo", ".vob", ".bup"].iter().any(|extension| name.ends_with(extension))
    };
    let main = files
        .iter()
        .position(|file| file.name.eq_ignore_ascii_case("video_ts.ifo"))
        .or_else(|| files.iter().position(|file| is_disc_file(file) && names::is_video(&file.name)));
    let Some(main) = main else {
        return;
    };
    for file in files.iter_mut().filter(|file| is_disc_file(file)) {
        file.disc = Disc::Part;
    }
    files[main].disc = Disc::Main;
}

/// The same for a Blu-ray without its `BDMV` folder: `index.bdmv` next to `STREAM`.
fn mark_loose_bluray(folder: &mut Folder) {
    let is_piece = |name: &str| BLURAY_FOLDERS.iter().any(|piece| name.eq_ignore_ascii_case(piece));
    let main = folder.files.iter().position(|file| file.name.eq_ignore_ascii_case("index.bdmv"));
    let Some(main) = main.filter(|_| folder.folders.iter().any(|child| child.name.eq_ignore_ascii_case("stream")))
    else {
        return;
    };
    let is_disc_file = |file: &&mut File| file.name.to_ascii_lowercase().ends_with(".bdmv");
    folder.files.iter_mut().filter(is_disc_file).for_each(|file| file.disc = Disc::Part);
    folder.folders.iter_mut().filter(|child| is_piece(&child.name)).for_each(mark_parts);
    folder.files[main].disc = Disc::Main;
}

fn mark_parts(folder: &mut Folder) {
    folder.files.iter_mut().for_each(|file| file.disc = Disc::Part);
    folder.folders.iter_mut().for_each(mark_parts);
}
