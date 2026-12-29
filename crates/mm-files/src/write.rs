//! Writes files in one step: a reader sees the old content or the new one, never a part.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use tempfile::{Builder, TempPath};

use crate::error::FileError;
use crate::os;
use crate::root::{LibraryRoot, parent};
use crate::trash;

/// Around six random letters. In a music library such a file can be the only copy of a song: never delete it there, see
/// [`LibraryRoot::recover_tags`].
pub(crate) const TEMP_PREFIX: &str = ".mm-write-";
pub(crate) const TEMP_SUFFIX: &str = ".tmp";

/// What happens to a file that is already there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Existing {
    /// The write fails.
    Keep,
    /// The old file goes to the trash.
    Trash,
    /// The old content is gone.
    Replace,
}

impl LibraryRoot {
    /// Writes a file; its folder must exist. A replaced file hands its permissions on.
    ///
    /// # Errors
    /// The path is not inside the root, a file is there and must be kept, or the disk refuses it. The old file is
    /// untouched then, or in the trash when the very last step failed.
    pub fn write(&self, path: &Path, content: &[u8], existing: Existing) -> Result<(), FileError> {
        self.write_with(path, &mut &*content, existing, trash::send)
    }

    /// Like [`Self::write`], with what is left in `content`, however large.
    ///
    /// # Errors
    /// The same, or `content` cannot be read.
    pub fn write_from(&self, path: &Path, content: &mut dyn Read, existing: Existing) -> Result<(), FileError> {
        self.write_with(path, content, existing, trash::send)
    }

    fn write_with(
        &self,
        path: &Path,
        content: &mut dyn Read,
        existing: Existing,
        trash: impl Fn(&Path) -> Result<(), FileError>,
    ) -> Result<(), FileError> {
        let target = self.resolve(path)?;
        let old = match target.symlink_metadata() {
            Ok(old) => Some(old),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        if old.as_ref().is_some_and(|old| old.is_dir() || existing == Existing::Keep) {
            return Err(FileError::TargetExists);
        }
        let temp = write_temp(parent(&target), content, old.filter(fs::Metadata::is_file).as_ref(), os::sync)?;
        if target.symlink_metadata().is_ok() {
            match existing {
                Existing::Keep => return Err(FileError::TargetExists),
                Existing::Trash => trash(&target)?,
                Existing::Replace => {
                    temp.persist(&target).map_err(|error| error.error)?;
                    return Ok(());
                }
            }
        }
        os::rename_no_replace(&temp, &target)?;
        // It has its real name now, there is nothing left to clean up.
        let _ = temp.keep();
        Ok(())
    }
}

/// The file is removed again when the result is dropped.
pub(crate) fn write_temp(
    folder: &Path,
    content: &mut dyn Read,
    old: Option<&fs::Metadata>,
    sync: fn(&File) -> io::Result<()>,
) -> io::Result<TempPath> {
    let mut builder = Builder::new();
    builder.prefix(TEMP_PREFIX).suffix(TEMP_SUFFIX);
    // Media servers often run as another user: as readable as any new file, not private as temporary files are.
    #[cfg(unix)]
    let permissions = <fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o666);
    #[cfg(unix)]
    builder.permissions(permissions);
    let mut file = builder.tempfile_in(folder)?;
    io::copy(content, &mut file)?;
    if let Some(old) = old
        && let Err(error) = file.as_file().set_permissions(old.permissions())
    {
        tracing::debug!(%error, "the volume does not keep permissions");
    }
    sync(file.as_file())?;
    Ok(file.into_temp_path())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use tempfile::TempDir;

    use super::*;

    const NFO: &str = "movie.nfo";

    fn folder() -> (TempDir, LibraryRoot) {
        let temp = tempfile::tempdir().unwrap();
        let root = LibraryRoot::open(temp.path()).unwrap();
        (temp, root)
    }

    fn names(folder: &TempDir) -> Vec<String> {
        let entries = fs::read_dir(folder.path()).unwrap();
        entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect()
    }

    #[test]
    fn an_existing_file_is_only_replaced_on_request() {
        let (temp, root) = folder();
        root.write(Path::new(NFO), b"old", Existing::Keep).unwrap();

        let refused = root.write(Path::new(NFO), b"new", Existing::Keep);

        assert!(matches!(refused, Err(FileError::TargetExists)));
        assert_eq!(fs::read(temp.path().join(NFO)).unwrap(), b"old");
        root.write(Path::new(NFO), b"new", Existing::Replace).unwrap();
        assert_eq!(fs::read(temp.path().join(NFO)).unwrap(), b"new");
        assert_eq!(names(&temp), [NFO]);
    }

    #[test]
    fn the_old_file_goes_to_the_trash_before_the_new_one_takes_its_name() {
        let (temp, root) = folder();
        root.write(Path::new(NFO), b"old", Existing::Trash).unwrap();
        let trashed = Cell::new(false);

        root.write_with(Path::new(NFO), &mut &b"new"[..], Existing::Trash, |path| {
            assert_eq!(fs::read(path).unwrap(), b"old");
            trashed.set(true);
            Ok(fs::remove_file(path)?)
        })
        .unwrap();

        assert!(trashed.get());
        assert_eq!(fs::read(temp.path().join(NFO)).unwrap(), b"new");
    }

    #[test]
    fn a_failing_trash_keeps_the_old_file() {
        let (temp, root) = folder();
        root.write(Path::new(NFO), b"old", Existing::Keep).unwrap();

        let result = root.write_with(Path::new(NFO), &mut &b"new"[..], Existing::Trash, |_| {
            Err(FileError::Trash("no trash".into()))
        });

        assert!(matches!(result, Err(FileError::Trash(_))));
        assert_eq!(fs::read(temp.path().join(NFO)).unwrap(), b"old");
        assert_eq!(names(&temp), [NFO]);
    }

    #[test]
    fn a_folder_is_never_replaced() {
        let (temp, root) = folder();
        fs::create_dir(temp.path().join(NFO)).unwrap();

        assert!(matches!(root.write(Path::new(NFO), b"new", Existing::Trash), Err(FileError::TargetExists)));
    }

    #[cfg(unix)]
    #[test]
    fn permissions_are_kept_and_new_files_are_not_private() {
        use std::os::unix::fs::PermissionsExt;
        let (temp, root) = folder();
        let mode = |name: &str| fs::metadata(temp.path().join(name)).unwrap().permissions().mode() & 0o777;
        fs::write(temp.path().join("plain"), "").unwrap();
        root.write(Path::new(NFO), b"old", Existing::Keep).unwrap();
        assert_eq!(mode(NFO), mode("plain"));
        fs::set_permissions(temp.path().join(NFO), fs::Permissions::from_mode(0o664)).unwrap();

        root.write(Path::new(NFO), b"new", Existing::Replace).unwrap();

        assert_eq!(mode(NFO), 0o664);
    }
}
