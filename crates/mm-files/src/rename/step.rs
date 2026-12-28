//! Single operations on the disk.

use std::fs::{self, Metadata};
use std::io;
use std::path::Path;

use mm_domain::rename::RenameOperation;

use super::PathFailure;
use super::paths::path_key;
use crate::error::FileError;
use crate::os;
use crate::root::LibraryRoot;

/// Returns whether anything changed on the disk.
pub fn run(root: &LibraryRoot, operation: &RenameOperation) -> Result<bool, PathFailure> {
    match operation {
        RenameOperation::CreateFolder { path } => {
            create_folder(root, path).map_err(|error| PathFailure::new(path, error))
        }
        RenameOperation::Move { from, to } => match move_entry(root, from, to) {
            Ok(()) => Ok(true),
            Err(error @ FileError::NotFound) => Err(PathFailure::new(from, error)),
            Err(error) => Err(PathFailure::new(to, error)),
        },
        RenameOperation::RemoveEmptyFolder { path } => {
            remove_empty(root, path).map_err(|error| PathFailure::new(path, error))
        }
        // The app has the Trash.
        RenameOperation::Trash { .. } => Ok(false),
    }
}

/// Fine when the folder is already there; returns whether it is new. The library knows of nothing in it then, so it can
/// just get the case of the path.
pub fn create_folder(root: &LibraryRoot, path: &Path) -> Result<bool, FileError> {
    let folder = root.resolve(path)?;
    match fs::create_dir(&folder) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && folder.is_dir() => {
            let there = folder.canonicalize()?;
            if there != folder && path_key(&there) == path_key(&folder) {
                fs::rename(there, folder)?;
            }
            Ok(false)
        }
        Err(error) => Err(error.into()),
    }
}

/// Never replaces anything and never copies.
pub fn move_entry(root: &LibraryRoot, from: &Path, to: &Path) -> Result<(), FileError> {
    let (source, target) = (root.resolve(from)?, root.resolve(to)?);
    let metadata = source.symlink_metadata()?;
    if is_same_entry(from, to, &metadata, target.symlink_metadata().ok().as_ref()) {
        // Both names lead to the one file, so there is nothing to replace.
        fs::rename(source, target)?;
    } else {
        os::rename_no_replace(&source, &target)?;
    }
    Ok(())
}

/// Whether both names, different in case or Unicode form, stand for the same file.
#[must_use]
pub fn is_same_entry(from: &Path, to: &Path, source: &Metadata, target: Option<&Metadata>) -> bool {
    target.is_some_and(|target| os::is_same_file(source, target)) && path_key(from) == path_key(to)
}

/// The system refuses to remove a folder that has something in it. A folder that stays is no reason to fail.
pub fn remove_empty(root: &LibraryRoot, path: &Path) -> Result<bool, FileError> {
    let folder = match root.resolve(path) {
        Err(FileError::NotFound) => return Ok(false),
        folder => folder?,
    };
    Ok(fs::remove_dir(folder).inspect_err(|error| tracing::debug!(%error, "folder kept")).is_ok())
}

/// `None` when nothing is there.
pub fn look_up(root: &LibraryRoot, path: &Path) -> Result<Option<Metadata>, FileError> {
    match root.resolve(path).and_then(|path| Ok(path.symlink_metadata()?)) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(FileError::NotFound) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The path to show for an operation.
pub fn main_path(operation: &RenameOperation) -> &Path {
    match operation {
        RenameOperation::CreateFolder { path }
        | RenameOperation::RemoveEmptyFolder { path }
        | RenameOperation::Trash { path, .. } => path,
        RenameOperation::Move { from, .. } => from,
    }
}
