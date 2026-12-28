//! The folder the user chose: whether it can be used, and what is in it.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use mm_domain::ids::Timestamp;
use mm_domain::jobs::ErrorCode;
use mm_domain::rows::ImageRef;
use mm_files::LibraryRoot;

use super::{IMAGES, LIBRARY, is_own, parse_image};
use crate::app::Core;
use crate::error::io_code;
use crate::{Error, Result};

/// What systems and NAS put into folders by themselves. Names with a dot in front do not count either.
const BY_SYSTEMS: [&str; 6] =
    ["Thumbs.db", "desktop.ini", "$RECYCLE.BIN", "System Volume Information", "@eaDir", "#recycle"];

/// What is in a folder that can hold an offline library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfflineFolder {
    Empty,
    /// The offline library of this app.
    Own,
    /// An offline library of another app or another drive.
    HasLibrary,
}

/// What became of the folder in the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfflineState {
    Written(Timestamp),
    /// It cannot be reached now.
    Away,
    /// Another library is there. Nothing is written until the folder is chosen again.
    Foreign,
}

/// How long a drive has to answer. One that hangs may never do.
const ANSWER: Duration = Duration::from_secs(5);
/// An unfinished file that is younger can still be in work.
const LEFT_AFTER: Duration = Duration::from_hours(1);

/// Whether an offline library is there. **Blocks**.
#[must_use]
pub fn has_library(folder: &Path) -> bool {
    folder.join(LIBRARY).metadata().is_ok_and(|file| file.is_file())
}

/// Opens a folder that has nothing to do with the libraries and the data of the app. It is never created: that could fill
/// the place where a drive belongs. Also gives the folders of libraries that are away.
pub fn open(core: &Core, folder: &Path) -> Result<(LibraryRoot, HashSet<PathBuf>)> {
    let root = LibraryRoot::open(folder)?;
    let libraries = core.store.libraries()?;
    let roots = || libraries.iter().flat_map(|library| &library.roots).map(|root| root.path.clone());
    let there = real_places(roots());
    let overlaps = |other: &Path| {
        // A drive that is away has the place it was stored with.
        let other = there.get(other).map_or(other, PathBuf::as_path);
        root.path().starts_with(other) || other.starts_with(root.path())
    };
    for library in &libraries {
        if library.roots.iter().any(|root| overlaps(&root.path)) {
            return Err(Error::RootOverlaps { path: folder.to_owned(), library: library.name.clone() });
        }
    }
    if overlaps(&core.folder.canonicalize().map_err(Error::DataFolder)?) {
        return Err(Error::File(ErrorCode::InvalidPath));
    }
    // Everything below is written and removed there.
    if root.path().join(IMAGES).symlink_metadata().is_ok_and(|images| !images.is_dir()) {
        return Err(Error::FolderNotEmpty);
    }
    Ok((root, roots().filter(|root| !there.contains_key(root)).collect()))
}

/// The folders that answer in time, with links resolved. Others are asked on threads that nobody waits for.
fn real_places(folders: impl Iterator<Item = PathBuf>) -> HashMap<PathBuf, PathBuf> {
    let (sender, receiver) = mpsc::channel();
    for folder in folders {
        let sender = sender.clone();
        thread::spawn(move || {
            if let Ok(place) = folder.canonicalize()
                && place.is_dir()
            {
                let _ = sender.send((folder, place));
            }
        });
    }
    drop(sender);
    let start = Instant::now();
    std::iter::from_fn(|| receiver.recv_timeout(ANSWER.saturating_sub(start.elapsed())).ok()).collect()
}

pub fn look_into(core: &Core, root: &LibraryRoot) -> Result<OfflineFolder> {
    if has_library(root.path()) {
        let is_own = is_own(&core.folder, root.path());
        return Ok(if is_own { OfflineFolder::Own } else { OfflineFolder::HasLibrary });
    }
    let entries = fs::read_dir(root.path()).map_err(|error| Error::File(io_code(&error)))?;
    for entry in entries {
        let name = entry.map_err(|error| Error::File(io_code(&error)))?.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with('.') && !BY_SYSTEMS.contains(&&*name) {
            return Err(Error::FolderNotEmpty);
        }
    }
    Ok(OfflineFolder::Empty)
}

pub struct OwnImage {
    pub image: ImageRef,
    pub path: PathBuf,
    pub is_empty: bool,
}

/// Removes what a crash in the middle of a write left. Links are not followed.
pub fn remove_unfinished(root: &LibraryRoot) -> io::Result<()> {
    let is_ours = |name: &str| {
        let random = name.strip_prefix(".mm-write-").and_then(|name| name.strip_suffix(".tmp"));
        random.is_some_and(|random| random.len() == 6 && random.bytes().all(|byte| byte.is_ascii_alphanumeric()))
    };
    let mut folders = vec![root.path().to_owned()];
    if let Ok(images) = fs::read_dir(root.path().join(IMAGES)) {
        let images = images.flatten().filter(|folder| {
            let name = folder.file_name();
            let is_number = name.to_string_lossy().bytes().all(|byte| byte.is_ascii_digit());
            is_number && folder.file_type().is_ok_and(|kind| kind.is_dir())
        });
        folders.extend(images.map(|folder| folder.path()));
    }
    for folder in folders {
        for file in fs::read_dir(folder)? {
            let file = file?;
            if !is_ours(&file.file_name().to_string_lossy()) {
                continue;
            }
            // Of the entry itself.
            let metadata = file.metadata()?;
            let age = metadata.modified()?.elapsed().unwrap_or_default();
            if metadata.is_file() && age >= LEFT_AFTER {
                fs::remove_file(file.path())?;
            }
        }
    }
    Ok(())
}

/// All images with a name of ours. Links are neither followed nor listed.
pub fn own_images(root: &LibraryRoot) -> io::Result<Vec<OwnImage>> {
    let folders = match fs::read_dir(root.path().join(IMAGES)) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        folders => folders?,
    };
    let mut found = Vec::new();
    for folder in folders {
        let folder = folder?;
        if !folder.file_type()?.is_dir() {
            continue;
        }
        let folder_name = folder.file_name();
        for file in fs::read_dir(folder.path())? {
            let file = file?;
            let image = parse_image(&folder_name.to_string_lossy(), &file.file_name().to_string_lossy());
            if let Some(image) = image.filter(|_| file.file_type().is_ok_and(|kind| kind.is_file())) {
                // Of the entry itself.
                let is_empty = file.metadata()?.len() == 0;
                found.push(OwnImage { image, path: file.path(), is_empty });
            }
        }
    }
    Ok(found)
}

/// Removes as many images as it can, and says if one stays.
pub fn remove(images: impl IntoIterator<Item = OwnImage>) -> io::Result<()> {
    let mut result = Ok(());
    for image in images {
        if let Err(error) = fs::remove_file(&image.path) {
            tracing::warn!(%error, "an image that nobody needs stays in the offline library");
            result = Err(error);
        }
    }
    result
}
