//! Whose folder it is. File ids mean something only together with the data they are from, and another drive or another app
//! can be at the same path. So the data folder has a random id, and an offline library has the id of its data.

use std::fs;
use std::hash::{BuildHasher as _, RandomState};
use std::io::{self, ErrorKind};
use std::path::Path;

use mm_files::{Existing, FileError, LibraryRoot};

/// In the data folder.
const OWN: &str = "offline.id";
/// In the offline library: the id, and in a second line the state of the library that was copied as a whole.
const THERE: &str = "library.id";
/// Hexadecimal digits.
const LENGTH: usize = 32;
/// Far more than is ever in such a file.
const LARGEST: u64 = 200;

fn read(path: &Path) -> Option<String> {
    fs::metadata(path).ok().filter(|file| file.is_file() && file.len() <= LARGEST)?;
    fs::read_to_string(path).ok()
}

fn own(data: &Path) -> Option<String> {
    read(&data.join(OWN)).filter(|id| id.len() == LENGTH)
}

/// The id of the data, a new one if there is none.
pub fn own_or_new(data: &Path) -> io::Result<String> {
    if let Some(id) = own(data) {
        return Ok(id);
    }
    let random = RandomState::new();
    let id = format!("{:016x}{:016x}", random.hash_one(0), random.hash_one(1));
    fs::write(data.join(OWN), &id)?;
    Ok(id)
}

/// To be called before other data takes the place of the present one.
pub fn forget_id(data: &Path) -> io::Result<()> {
    match fs::remove_file(data.join(OWN)) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Whether the offline library in `folder` is one of this data. **Blocks**.
pub fn is_own(data: &Path, folder: &Path) -> bool {
    own(data).is_some_and(|id| read(&folder.join(THERE)).is_some_and(|there| there.lines().next() == Some(&id)))
}

/// Whether this state of the library was copied as a whole.
pub fn has_state(folder: &Path, state: &str) -> bool {
    read(&folder.join(THERE)).is_some_and(|there| there.lines().nth(1) == Some(state))
}

/// Before another database comes: its owner must not take the library for the one it wrote.
pub fn clear(root: &LibraryRoot) -> io::Result<()> {
    match fs::remove_file(root.path().join(THERE)) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// An empty state never counts as copied.
pub fn write(root: &LibraryRoot, id: &str, state: &str) -> Result<(), FileError> {
    root.write(Path::new(THERE), format!("{id}\n{state}").as_bytes(), Existing::Replace)
}
