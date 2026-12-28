//! The only use of the unmaintained `trash` crate.

use std::path::Path;

use crate::error::FileError;
use crate::root::LibraryRoot;

impl LibraryRoot {
    /// Moves a file or folder to the trash of the system.
    ///
    /// # Errors
    /// The path is not inside the root, nothing is there, or the volume has no trash. Nothing is deleted then.
    pub fn move_to_trash(&self, path: &Path) -> Result<(), FileError> {
        let path = self.resolve(path)?;
        path.symlink_metadata()?;
        send(&path)
    }
}

pub fn send(path: &Path) -> Result<(), FileError> {
    #[allow(unused_mut, reason = "changed on macOS only")]
    let mut context = trash::TrashContext::new();
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        // The default asks Finder, which needs a permission and plays a sound for every file.
        context.set_delete_method(DeleteMethod::NsFileManager);
    }
    context.delete(path).map_err(|error| FileError::Trash(error.to_string()))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    #[ignore = "puts a small file into the real trash"]
    fn moves_a_file_to_the_trash() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("mm-files-test.txt"), "test").unwrap();
        let root = LibraryRoot::open(temp.path()).unwrap();

        root.move_to_trash(Path::new("mm-files-test.txt")).unwrap();

        assert!(!temp.path().join("mm-files-test.txt").exists());
    }
}
