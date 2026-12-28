//! Compares a whole plan with the disk before anything is changed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use mm_domain::ids::RootId;
use mm_domain::rename::{JournaledOperation, RenameOperation};

use super::overlay::{Origin, Overlay};
use super::paths::{UnsafePaths, path_key};
use super::{PathFailure, items};
use crate::error::FileError;
use crate::os;
use crate::root::{LibraryRoot, file_name, parent};

/// For each item, why it must not run. Items may count on the ones before them.
pub fn check(
    operations: &[JournaledOperation],
    roots: &HashMap<RootId, Result<LibraryRoot, FileError>>,
) -> Vec<Option<PathFailure>> {
    let mut checks: HashMap<RootId, RootCheck> = HashMap::new();
    let mut unsafe_paths = UnsafePaths::default();
    let mut refusals = Vec::new();
    for item in items(operations) {
        let root_id = item[0].root_id;
        let result = match (roots.get(&root_id), unsafe_paths.first_of(item)) {
            (Some(Ok(root)), None) => checks.entry(root_id).or_insert_with(|| RootCheck::new(root)).item(item),
            (Some(Ok(_)), Some(path)) => Err(PathFailure::new(path, FileError::DependsOnFailed)),
            // The folder of the library is offline.
            _ => Err(PathFailure::new(Path::new(""), FileError::NotFound)),
        };
        if result.is_err() {
            unsafe_paths.add(item);
        }
        refusals.push(result.err());
    }
    refusals
}

#[derive(Clone)]
struct Folder {
    path: PathBuf,
    /// `None` for a folder of the plan, which gets the volume of the folder it is made in.
    volume: Option<u64>,
}

struct RootCheck<'a> {
    root: &'a LibraryRoot,
    overlay: Overlay,
    /// Existing folders by their path in the root. Most files share their folder with others.
    folders: HashMap<PathBuf, Folder>,
}

impl<'a> RootCheck<'a> {
    fn new(root: &'a LibraryRoot) -> Self {
        Self { root, overlay: Overlay::default(), folders: HashMap::new() }
    }

    fn item(&mut self, item: &[JournaledOperation]) -> Result<(), PathFailure> {
        let start = self.overlay.now();
        let result = item.iter().try_for_each(|operation| self.operation(&operation.operation));
        if result.is_err() {
            self.overlay.revert_to(start);
        }
        result
    }

    fn operation(&mut self, operation: &RenameOperation) -> Result<(), PathFailure> {
        match operation {
            RenameOperation::CreateFolder { path } => {
                self.create_folder(path).map_err(|error| PathFailure::new(path, error))
            }
            RenameOperation::Move { from, to } => self.rename(from, to),
            RenameOperation::RemoveEmptyFolder { path } => {
                file_name(path).map_err(|error| PathFailure::new(path, error))?;
                self.overlay.remove(path);
                Ok(())
            }
            RenameOperation::Trash { path, .. } => {
                self.source_volume(path).map_err(|error| PathFailure::new(path, error))?;
                self.overlay.remove(path);
                Ok(())
            }
        }
    }

    fn create_folder(&mut self, path: &Path) -> Result<(), FileError> {
        file_name(path)?;
        if self.exists(path)? {
            return self.folder(path).map(|_| ());
        }
        self.folder(parent(path))?;
        self.overlay.create(path);
        Ok(())
    }

    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), PathFailure> {
        let source = self.source_volume(from).map_err(|error| PathFailure::new(from, error))?;
        self.target(from, to, source).map_err(|error| PathFailure::new(to, error))?;
        self.overlay.rename(from, to);
        Ok(())
    }

    /// The volume a file is on, or `None` for a folder of the plan.
    fn source_volume(&mut self, from: &Path) -> Result<Option<u64>, FileError> {
        file_name(from)?;
        match self.overlay.origin(from) {
            Origin::Disk(path) => {
                let real = self.disk_path(&path)?;
                Ok(Some(os::volume(&real.symlink_metadata()?)))
            }
            Origin::NewFolder => Ok(None),
            Origin::Nothing => Err(FileError::NotFound),
        }
    }

    fn target(&mut self, from: &Path, to: &Path, source: Option<u64>) -> Result<(), FileError> {
        file_name(to)?;
        let (from_key, to_key) = (path_key(from), path_key(to));
        if to_key.strip_prefix(&from_key).is_some_and(|rest| rest.starts_with('/')) {
            return Err(FileError::InvalidPath);
        }
        // With equal keys both names are the same file, or the move itself finds out that they are not.
        if from_key != to_key && self.exists(to)? {
            return Err(FileError::TargetExists);
        }
        let folder = self.folder(parent(to))?;
        match (source, folder.volume) {
            (Some(source), Some(target)) if source != target => Err(FileError::OtherVolume),
            _ => Ok(()),
        }
    }

    fn exists(&mut self, path: &Path) -> Result<bool, FileError> {
        match self.overlay.origin(path) {
            Origin::Disk(path) => match self.disk_path(&path).and_then(|real| Ok(real.symlink_metadata()?)) {
                Ok(_) => Ok(true),
                Err(FileError::NotFound) => Ok(false),
                Err(error) => Err(error),
            },
            Origin::NewFolder => Ok(true),
            Origin::Nothing => Ok(false),
        }
    }

    /// A folder at this point of the plan.
    fn folder(&mut self, path: &Path) -> Result<Folder, FileError> {
        match self.overlay.origin(path) {
            Origin::Disk(path) => self.disk_folder(&path),
            Origin::NewFolder => {
                let volume = self.folder(parent(path))?.volume;
                Ok(Folder { path: PathBuf::new(), volume })
            }
            Origin::Nothing => Err(FileError::NotFound),
        }
    }

    fn disk_path(&mut self, path: &Path) -> Result<PathBuf, FileError> {
        Ok(self.disk_folder(parent(path))?.path.join(file_name(path)?))
    }

    fn disk_folder(&mut self, path: &Path) -> Result<Folder, FileError> {
        if let Some(folder) = self.folders.get(path) {
            return Ok(folder.clone());
        }
        let real = self.root.folder(path)?;
        let metadata = real.metadata()?;
        if !metadata.is_dir() {
            return Err(FileError::TargetExists);
        }
        let folder = Folder { path: real, volume: Some(os::volume(&metadata)) };
        self.folders.insert(path.to_owned(), folder.clone());
        Ok(folder)
    }
}
