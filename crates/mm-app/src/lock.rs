//! One process at a time works with the data of the app. SQLite alone would keep the database whole, but jobs of two
//! processes would not know of each other, and a rename in work would look like an interrupted one.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use crate::{Error, Result};

const FILE: &str = "in-use.lock";
/// A process that was just started by the last owner can hold the file for a moment.
const PATIENCE: Duration = Duration::from_millis(500);
const POLL: Duration = Duration::from_millis(20);

/// The system lets go when the file is closed, also after a crash. The file itself stays.
pub fn take(folder: &Path) -> Result<File> {
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(folder.join(FILE));
    let file = file.map_err(Error::DataFolder)?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if start.elapsed() < PATIENCE => thread::sleep(POLL),
            Err(TryLockError::WouldBlock) => return Err(Error::InUse),
            Err(TryLockError::Error(error)) if has_no_locks(&error) => {
                tracing::warn!("this drive has no locks, so nothing keeps a second app away");
                return Ok(file);
            }
            Err(TryLockError::Error(error)) => return Err(Error::DataFolder(error)),
        }
    }
}

/// Some network drives say it one way, some the other.
fn has_no_locks(error: &std::io::Error) -> bool {
    #[cfg(unix)]
    if error.raw_os_error() == Some(rustix::io::Errno::NOLCK.raw_os_error()) {
        return true;
    }
    error.kind() == ErrorKind::Unsupported
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_drive_without_locks_is_no_failure() {
        use rustix::io::Errno;
        let is_fine = |errno: Errno| has_no_locks(&std::io::Error::from_raw_os_error(errno.raw_os_error()));
        assert!(is_fine(Errno::NOLCK) && is_fine(Errno::NOTSUP));
        assert!(!is_fine(Errno::IO) && !is_fine(Errno::ACCESS));
    }
}
