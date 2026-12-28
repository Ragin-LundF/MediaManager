//! The gate to a library folder: turns relative paths into real ones and keeps them inside.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::error::FileError;

/// An existing root folder of a library.
#[derive(Debug, Clone)]
pub struct LibraryRoot {
    /// With all links resolved.
    path: PathBuf,
}

impl LibraryRoot {
    /// # Errors
    /// The folder does not exist or cannot be reached.
    pub fn open(path: &Path) -> Result<Self, FileError> {
        let path = path.canonicalize()?;
        if path.is_dir() { Ok(Self { path }) } else { Err(FileError::NotFound) }
    }

    /// The real place of a file or folder, which need not exist; its folder must. The last part of the path is not
    /// followed when it is a link.
    ///
    /// # Errors
    /// The path is not a plain relative path, its folder is missing, or a link leads out of the root.
    pub fn resolve(&self, path: &Path) -> Result<PathBuf, FileError> {
        let name = file_name(path)?;
        Ok(self.folder(parent(path))?.join(name))
    }

    /// The real place of an existing folder; an empty path is the root.
    pub(crate) fn folder(&self, path: &Path) -> Result<PathBuf, FileError> {
        if !is_plain(path) {
            return Err(FileError::InvalidPath);
        }
        let real = self.path.join(path).canonicalize()?;
        if real.starts_with(&self.path) { Ok(real) } else { Err(FileError::OutsideRoot) }
    }

    /// Creates a folder and the ones above it where they are missing.
    ///
    /// # Errors
    /// As [`Self::resolve`], or the disk refuses it.
    pub fn create_folders(&self, path: &Path) -> Result<(), FileError> {
        let mut folder = PathBuf::new();
        for part in path.components() {
            folder.push(part);
            if let Err(error) = fs::create_dir(self.resolve(&folder)?)
                && error.kind() != io::ErrorKind::AlreadyExists
            {
                return Err(error.into());
            }
        }
        Ok(())
    }
}

pub(crate) fn file_name(path: &Path) -> Result<&OsStr, FileError> {
    if !is_plain(path) {
        return Err(FileError::InvalidPath);
    }
    path.file_name().ok_or(FileError::InvalidPath)
}

pub(crate) fn parent(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new(""))
}

fn is_plain(path: &Path) -> bool {
    path.components().all(|part| matches!(part, Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_paths_that_leave_the_root() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("root/inside")).unwrap();
        let root = LibraryRoot::open(&temp.path().join("root")).unwrap();

        for path in ["", "../other", "inside/../../other", "/etc/passwd"] {
            assert!(matches!(root.resolve(Path::new(path)), Err(FileError::InvalidPath)), "{path}");
        }
        assert!(root.resolve(Path::new("inside/new.nfo")).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links_out_of_the_root_but_not_links_within() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("root/inside")).unwrap();
        fs::create_dir(temp.path().join("root-other")).unwrap();
        symlink(temp.path().join("root-other"), temp.path().join("root/out")).unwrap();
        symlink("inside", temp.path().join("root/in")).unwrap();
        let root = LibraryRoot::open(&temp.path().join("root")).unwrap();

        assert!(matches!(root.resolve(Path::new("out/a.nfo")), Err(FileError::OutsideRoot)));
        assert!(matches!(root.create_folders(Path::new("out/new")), Err(FileError::OutsideRoot)));
        assert!(root.resolve(Path::new("in/a.nfo")).is_ok());
    }
}
