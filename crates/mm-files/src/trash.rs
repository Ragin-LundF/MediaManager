//! The only use of the unmaintained `trash` crate, and the recycle bin of a NAS where the system has no trash.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::error::FileError;
use crate::os;
use crate::root::LibraryRoot;

/// Folders at the top of a share in which Synology and QNAP keep what was deleted. They exist only when switched on.
const NAS_BINS: [&str; 2] = ["#recycle", "@Recycle"];
/// Files of one name in the same folder of a bin.
const MOST_COPIES: u32 = 1000;

impl LibraryRoot {
    /// Moves a file or folder to the trash of the system, or to the recycle bin of the NAS if its volume has no trash.
    ///
    /// # Errors
    /// The path is not inside the root, nothing is there, or the volume has neither. Nothing is deleted then.
    pub fn move_to_trash(&self, path: &Path) -> Result<(), FileError> {
        let path = self.resolve(path)?;
        path.symlink_metadata()?;
        send(&path)
    }

    /// Deletes a file or folder for good. Only for what the user agreed to lose, see [`FileError::NoTrash`].
    ///
    /// # Errors
    /// The path is not inside the root, nothing is there, or the disk refuses it.
    pub fn delete(&self, path: &Path) -> Result<(), FileError> {
        let path = self.resolve(path)?;
        if path.symlink_metadata()?.is_dir() {
            fs::remove_dir_all(&path)?;
        } else {
            fs::remove_file(&path)?;
        }
        Ok(())
    }

    /// Like [`Self::delete`], but only `entries`, which name a folder before what is in it: whatever else came into a
    /// folder stays, with the folder. `deleted` gets those that are gone, also when an error ends it.
    ///
    /// # Errors
    /// The same, or a folder is not empty in the end.
    pub fn delete_only(&self, entries: &[&Path], deleted: &mut Vec<PathBuf>) -> Result<(), FileError> {
        for entry in entries.iter().rev() {
            let path = self.resolve(entry)?;
            let is_folder = match path.symlink_metadata() {
                Ok(found) => found.is_dir(),
                // Some volumes remove `._name` with its file.
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            if is_folder { fs::remove_dir(&path) } else { fs::remove_file(&path) }?;
            deleted.push((*entry).to_owned());
        }
        Ok(())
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
    let Err(error) = context.delete(path) else { return Ok(()) };
    let reason = match to_nas_bin(path, volume_of(path)?) {
        Ok(true) => return Ok(()),
        Ok(false) => error.to_string(),
        Err(bin) => format!("{error}; recycle bin of the NAS: {bin}"),
    };
    // A drive of this computer has a trash. If it fails there, deleting is no way out.
    Err(if os::is_network(path) { FileError::NoTrash(reason) } else { FileError::Trash(reason) })
}

/// The folder at which the volume of `path` is mounted.
fn volume_of(path: &Path) -> io::Result<&Path> {
    let volume = os::volume(&path.symlink_metadata()?);
    let is_there = |folder: &&Path| folder.symlink_metadata().is_ok_and(|found| os::volume(&found) == volume);
    Ok(path.ancestors().skip(1).take_while(is_there).last().unwrap_or(path))
}

/// Keeps the folders above the file, as the NAS does. `false` when there is no bin at the top of the volume.
fn to_nas_bin(path: &Path, volume: &Path) -> io::Result<bool> {
    let bins = NAS_BINS.iter().map(|name| volume.join(name));
    let Some(bin) = bins.into_iter().find(|bin| bin.symlink_metadata().is_ok_and(|found| found.is_dir())) else {
        return Ok(false);
    };
    let (Ok(inside), Some(name)) = (path.strip_prefix(volume), path.file_name()) else { return Ok(false) };
    let folder = bin.join(inside.parent().unwrap_or(Path::new("")));
    fs::create_dir_all(&folder)?;
    for copy in 1..=MOST_COPIES {
        match os::rename_no_replace(path, &folder.join(copy_name(name.as_ref(), copy))) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            result => return result.map(|()| true),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// `poster.jpg`, then `poster (2).jpg`
fn copy_name(name: &Path, copy: u32) -> OsString {
    if copy == 1 {
        return name.into();
    }
    let mut numbered = name.file_stem().unwrap_or_default().to_owned();
    numbered.push(format!(" ({copy})"));
    if let Some(extension) = name.extension() {
        numbered.push(".");
        numbered.push(extension);
    }
    numbered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nas_bin_keeps_the_folders_and_every_copy() {
        let temp = tempfile::tempdir().unwrap();
        let share = temp.path();
        let poster = share.join("movie/Heat (1995)/poster.jpg");
        fs::create_dir_all(poster.parent().unwrap()).unwrap();
        fs::write(&poster, "first").unwrap();
        assert!(!to_nas_bin(&poster, share).unwrap(), "no bin, nothing happens");
        assert!(poster.exists());

        fs::create_dir(share.join("#recycle")).unwrap();
        for content in ["first", "second", "third"] {
            fs::write(&poster, content).unwrap();
            assert!(to_nas_bin(&poster, share).unwrap());
            assert!(!poster.exists());
        }
        let bin = share.join("#recycle/movie/Heat (1995)");
        let read = |name: &str| fs::read_to_string(bin.join(name)).unwrap();
        assert_eq!([read("poster.jpg"), read("poster (2).jpg"), read("poster (3).jpg")], ["first", "second", "third"]);

        assert!(to_nas_bin(&share.join("movie"), share).unwrap(), "a folder as well");
        assert!(share.join("#recycle/movie (2)").is_dir());
    }

    #[test]
    fn a_file_or_folder_is_deleted_but_not_what_a_link_leads_to() {
        let temp = tempfile::tempdir().unwrap();
        for folder in ["library/Heat", "elsewhere"] {
            fs::create_dir_all(temp.path().join(folder)).unwrap();
            fs::write(temp.path().join(folder).join("a.mkv"), "a").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(temp.path().join("elsewhere"), temp.path().join("library/Heat/link")).unwrap();
        let root = LibraryRoot::open(&temp.path().join("library")).unwrap();
        root.delete(Path::new("Heat/a.mkv")).unwrap();
        root.delete(Path::new("Heat")).unwrap();
        assert!(matches!(root.delete(Path::new("Heat")), Err(FileError::NotFound)));
        assert!(root.delete(Path::new("../elsewhere")).is_err());
        assert!(temp.path().join("elsewhere/a.mkv").exists() && temp.path().join("library").exists());
        assert!(!os::is_network(temp.path()));
    }

    #[test]
    fn only_what_is_listed_is_deleted() {
        let temp = tempfile::tempdir().unwrap();
        let root = LibraryRoot::open(temp.path()).unwrap();
        let entries = ["Heat", "Heat/a.nfo", "Heat/art", "Heat/art/b.jpg"].map(Path::new);
        for is_changed in [true, false] {
            fs::create_dir_all(temp.path().join("Heat/art")).unwrap();
            for file in ["Heat/a.nfo", "Heat/art/b.jpg"] {
                fs::write(temp.path().join(file), "a").unwrap();
            }
            let new = temp.path().join("Heat/art/new.mkv");
            if is_changed {
                fs::write(&new, "a").unwrap();
            }
            assert_eq!(root.delete_only(&entries, &mut Vec::new()).is_err(), is_changed);
            assert_eq!(new.exists(), is_changed);
            let _ = fs::remove_file(new);
        }
        assert!(!temp.path().join("Heat").exists());
    }

    #[test]
    fn the_volume_of_a_file_is_above_it() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().canonicalize().unwrap().join("a.txt");
        fs::write(&file, "a").unwrap();
        let volume = volume_of(&file).unwrap();
        assert!(file.starts_with(volume) && volume != file);
        assert!(volume.parent().is_none_or(|above| {
            os::volume(&above.symlink_metadata().unwrap()) != os::volume(&volume.symlink_metadata().unwrap())
        }));
    }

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
