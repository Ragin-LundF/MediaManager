//! Walks library roots, groups files into movies, shows and albums, detects changes. Read-only.
//!
//! [`scan_root`] compares one root folder with what the library remembers of it. Only names, sizes and time stamps are
//! read, never the content of a file.

mod bases;
mod folders;
mod mixed;
mod movies;
pub mod music;
mod names;
mod part;
mod result;
mod shows;
mod snapshot;
mod touched;
mod videos;
mod walk;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fs, io};

use mm_domain::files::{KnownFile, KnownFolder};
use mm_domain::jobs::{ErrorCode, ItemError};
use mm_domain::library::{LibraryKind, LibraryRoot};

pub use bases::Bases;
pub use mixed::show_folder_of;
pub use names::{
    Marker, before_marker, is_grouping_folder, is_ignore_marker, is_ignored, is_ignored_folder, is_useful, marker_kind,
    part_word, stem,
};
pub use part::Only;
pub use result::{
    AlbumGroup, EpisodeGroup, FileChange, FolderGroup, MovieGroup, RootScan, ScannedFile, SeasonGroup, ShowGroup,
    TrackGroup, all_files,
};
pub use touched::{has_changes, is_noise};
pub use videos::version_label;
pub use walk::{is_disc_folder, modified_of, timestamp_of};

use crate::part::Part;
use crate::snapshot::Snapshot;
use crate::walk::Walker;

/// Reading folders is waiting, not computing: more threads than cores pay off, most of all on network shares.
const THREADS: usize = 16;

pub struct ScanRequest<'a> {
    pub kind: LibraryKind,
    pub root: &'a LibraryRoot,
    /// What the library remembers; files of other roots are ignored.
    pub known: &'a [KnownFile],
    /// Of all roots of the library. Only a mixed one and one for music ask for them, and a scan of some folders.
    pub folders: &'a [KnownFolder],
    /// Words of the settings that are never part of a title.
    pub bad_words: &'a [String],
    /// Names of folders that are not scanned, in any case. Files the library has in them count as vanished.
    pub skipped_folders: &'a [String],
    /// `None` scans the whole root.
    pub only: Option<Only<'a>>,
}

#[derive(Debug, Clone, Copy)]
pub struct ScanProgress<'a> {
    /// Folders and files read so far. The total is not known before the end.
    pub folders: u32,
    pub files: u32,
    /// Relative to the root.
    pub current: &'a Path,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ScanError {
    #[error("the scan was cancelled")]
    Cancelled,
    /// The root cannot be read, or it is empty although the library has files in it (an unmounted share looks so).
    #[error("the root folder is offline ({0:?})")]
    Offline(ErrorCode),
}

/// Scans one root folder. Blocks; `on_progress` is called from several threads.
///
/// # Errors
/// When the root is offline or `cancel` was set. Nothing is known about any file then.
pub fn scan_root(
    request: &ScanRequest<'_>,
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(ScanProgress<'_>) + Sync),
) -> Result<RootScan, ScanError> {
    let root = &request.root.path;
    let snapshot = Snapshot::new(request.root, request.known);
    check_online(request, &snapshot)?;

    let Some(only) = request.only else {
        return scan_part(request, None, &snapshot, cancel, on_progress);
    };
    let mut part = Part::new(only.folders.to_vec(), &snapshot, request);
    loop {
        let mut scan = scan_part(request, Some(&part), &snapshot, cancel, on_progress)?;
        let more = part.lacks(&scan, &snapshot, root);
        if more.is_empty() {
            part.limit(&mut scan, only.unassigned);
            return Ok(scan);
        }
        part = part.with(more, &snapshot, request);
    }
}

fn scan_part(
    request: &ScanRequest<'_>,
    part: Option<&Part>,
    snapshot: &Snapshot<'_>,
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(ScanProgress<'_>) + Sync),
) -> Result<RootScan, ScanError> {
    let walker = Walker::new(request, part, snapshot, cancel, on_progress);
    let mut tree = match rayon::ThreadPoolBuilder::new().num_threads(THREADS).build() {
        Ok(pool) => pool.install(|| walker.read_root()),
        Err(error) => {
            tracing::warn!(%error, "no threads for the scan");
            walker.read_root()
        }
    };
    let problems = walker.into_problems();
    if cancel.load(Ordering::Relaxed) {
        return Err(ScanError::Cancelled);
    }
    // The share may have gone away meanwhile.
    check_online(request, snapshot)?;

    if let Some(part) = part {
        part.fill(&mut tree, snapshot);
    }
    let vanished = snapshot.vanished(&tree, &problems, part);
    let mut scan = match request.kind {
        LibraryKind::Movies => movies::group(&tree, &vanished, request.bad_words),
        LibraryKind::Tv => shows::group(&tree, &vanished, request.bad_words),
        LibraryKind::Mixed => mixed::group(tree, &vanished, request),
        LibraryKind::Music => music::group(&tree, &vanished, request),
    };
    scan.missing = vanished.ids;
    scan.errors = problems
        .into_iter()
        .filter(|problem| part.is_none_or(|part| part.holds(&problem.path) || part.is_above(&problem.path)))
        .map(|problem| ItemError { item: None, label: problem.path.display().to_string(), code: problem.code })
        .collect();
    Ok(scan)
}

/// Whether nothing is in a library folder for a scan: so looks the folder that a share or drive was mounted at.
///
/// # Errors
/// The folder cannot be read.
pub fn looks_empty(root: &Path, library: LibraryKind) -> io::Result<bool> {
    let is_ignored = |name: &str| names::is_ignored_in(name, library);
    fs::read_dir(root)?
        .try_fold(true, |is_empty, entry| Ok(is_empty && entry?.file_name().to_str().is_some_and(is_ignored)))
}

fn check_online(request: &ScanRequest<'_>, snapshot: &Snapshot<'_>) -> Result<(), ScanError> {
    let is_empty =
        looks_empty(&request.root.path, request.kind).map_err(|error| ScanError::Offline(error_code(&error)))?;
    if is_empty && snapshot.has_files() { Err(ScanError::Offline(ErrorCode::NotFound)) } else { Ok(()) }
}

fn error_code(error: &io::Error) -> ErrorCode {
    match error.kind() {
        io::ErrorKind::NotFound => ErrorCode::NotFound,
        io::ErrorKind::PermissionDenied => ErrorCode::PermissionDenied,
        _ => ErrorCode::Internal,
    }
}
