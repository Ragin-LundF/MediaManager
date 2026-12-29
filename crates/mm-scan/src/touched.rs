//! Whether a scan would find something new, looking only at some paths. Read-only.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fs, io};

use mm_domain::library::LibraryKind;

use crate::folders::Disc;
use crate::result::FileChange;
use crate::snapshot::{ByPath, Snapshot, at_or_below, collect_ids, key};
use crate::walk::{File, Node, Walker, is_disc_folder};
use crate::{ScanRequest, modified_of, names};

/// Whether something at `path`, relative to a root, can never matter to a scan: hidden files and those of the system,
/// also what this app writes to for a moment.
#[must_use]
pub fn is_noise(path: &Path, library: LibraryKind) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    name.is_some_and(|name| names::is_ignored_in(name, library))
        || folders_above(path).any(|name| names::is_ignored_folder_in(name, library))
}

/// Whether the library does not know yet what is at one of `paths`, relative to the root, which must be there.
/// `unassigned`: the videos the last scan found no item for, relative to the root as well. Files a scan has no use for,
/// like `Heat.mkv.part`, only count when the library had them and they are gone. Blocks; stops early when `cancel` is set.
#[must_use]
pub fn has_changes<'a>(
    request: &ScanRequest<'_>,
    unassigned: &[PathBuf],
    paths: impl IntoIterator<Item = &'a PathBuf>,
    cancel: &AtomicBool,
) -> bool {
    let snapshot = Snapshot::new(request.root, request.known);
    let walker = Walker::new(request, None, &snapshot, cancel, &|_| {});
    let unassigned = unassigned.iter().filter_map(|video| Some((key(video)?, video.as_path()))).collect();
    let library =
        Library { root: &request.root.path, kind: request.kind, walker: &walker, snapshot: &snapshot, unassigned };
    paths.into_iter().take_while(|_| !cancel.load(Ordering::Relaxed)).any(|path| {
        // What cannot be read is for the scan to report.
        library.is_changed(path).unwrap_or(true)
    })
}

struct Library<'a> {
    root: &'a Path,
    kind: LibraryKind,
    walker: &'a Walker<'a, 'a>,
    snapshot: &'a Snapshot<'a>,
    unassigned: ByPath<'a, &'a Path>,
}

impl Library<'_> {
    fn is_changed(&self, path: &Path) -> io::Result<bool> {
        if folders_above(path).any(|name| self.walker.is_skipped(name)) {
            return Ok(false);
        }
        let path = &as_on_disk(self.root, path);
        let name = path.file_name().and_then(|name| name.to_str());
        let is_in_disc = folders_above(path).any(is_disc_folder);
        let metadata = match fs::metadata(self.root.join(path)) {
            Ok(metadata) => metadata,
            Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                return Ok(is_in_disc
                    || self.snapshot.has_others_in(path, &HashSet::new())
                    || self.lost_unassigned_in(path));
            }
            Err(error) => return Err(error),
        };
        if !metadata.is_dir() {
            let change = self.snapshot.change_of(path, metadata.len(), modified_of(&metadata));
            return Ok(self.is_news(
                path,
                is_in_disc || name.is_none_or(|name| names::is_useful(name, self.kind)),
                change,
            ));
        }
        let Some(name) = name.filter(|_| !is_in_disc) else { return Ok(true) };
        let mut seen = HashSet::new();
        let has_new = match self.walker.read_subfolder(path, name.to_owned(), &[fs::canonicalize(self.root)?])? {
            // A skipped folder.
            None => return Ok(false),
            Some(Node::Folder(folder)) => {
                collect_ids(&folder, &mut seen);
                folder.has_changes && folder.all_files(&|_| false).iter().any(|(_, file)| self.is_new_file(file))
            }
            Some(Node::Files(files)) => {
                seen.extend(files.iter().filter_map(|file| file.change.known()));
                files.iter().any(|file| self.is_new_file(file))
            }
        };
        Ok(has_new || self.snapshot.has_others_in(path, &seen) || self.lost_unassigned_in(path))
    }

    fn is_new_file(&self, file: &File) -> bool {
        self.is_news(&file.path, file.disc != Disc::No || names::is_useful(&file.name, self.kind), file.change)
    }

    fn is_news(&self, path: &Path, is_useful: bool, change: FileChange) -> bool {
        let is_unassigned = || key(path).is_some_and(|key| self.unassigned.contains_key(&key));
        is_useful && !matches!(change, FileChange::Unchanged(_)) && !is_unassigned()
    }

    fn lost_unassigned_in(&self, path: &Path) -> bool {
        let is_gone = |video: &&Path| matches!(self.root.join(video).try_exists(), Ok(false));
        key(path).is_some_and(|path| at_or_below(&self.unassigned, &path).any(is_gone))
    }
}

/// After `heat` became `Heat`, the old name still leads to the file on most volumes of a Mac.
fn as_on_disk(root: &Path, path: &Path) -> PathBuf {
    let real = || {
        let real = fs::canonicalize(root.join(path)).ok()?;
        let real = real.strip_prefix(fs::canonicalize(root).ok()?).ok()?.to_owned();
        (names::folded(real.to_str()?) == names::folded(path.to_str()?)).then_some(real)
    };
    real().unwrap_or_else(|| path.to_owned())
}

fn folders_above(path: &Path) -> impl Iterator<Item = &str> {
    path.parent().into_iter().flat_map(Path::components).filter_map(|part| match part {
        Component::Normal(name) => name.to_str(),
        _ => None,
    })
}
