//! What the standard library lacks: a rename that never replaces, and the identity of a file.

use std::fs::{self, File, Metadata};
use std::io;
use std::path::Path;

/// Renames in one step and fails with `AlreadyExists` when the target is there.
#[cfg(unix)]
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use rustix::io::Errno;

    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        // Network and FAT volumes may not know the flag.
        Err(Errno::NOTSUP | Errno::INVAL | Errno::NOSYS) => rename_after_check(from, to),
        result => Ok(result?),
    }
}

#[cfg(not(unix))]
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    rename_after_check(from, to)
}

// shortcut: another program can create the target between check and rename; no better way on such volumes.
fn rename_after_check(from: &Path, to: &Path) -> io::Result<()> {
    match fs::symlink_metadata(to) {
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
        Err(error) => Err(error),
    }
}

/// Whether two lookups found the same file.
#[cfg(unix)]
pub fn is_same_file(left: &Metadata, right: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (left.dev(), left.ino()) == (right.dev(), right.ino())
}

// shortcut: renames that change the case only are refused on Windows; needs file ids once that system is supported.
#[cfg(not(unix))]
pub fn is_same_file(_: &Metadata, _: &Metadata) -> bool {
    false
}

/// The same number for everything on one volume.
#[cfg(unix)]
#[must_use]
pub fn volume(metadata: &Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::dev(metadata)
}

#[cfg(not(unix))]
#[must_use]
pub fn volume(_: &Metadata) -> u64 {
    0
}

/// Whether `path` lies on a drive of another computer.
#[cfg(target_os = "macos")]
#[must_use]
pub fn is_network(path: &Path) -> bool {
    /// `MNT_LOCAL`
    const LOCAL: u32 = 0x1000;
    rustix::fs::statfs(path).is_ok_and(|volume| volume.f_flags & LOCAL == 0)
}

// shortcut: a network drive without a trash counts as a local one, so files stay there; needs the type of the volume
// once other systems are supported.
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn is_network(_: &Path) -> bool {
    false
}

/// How much fits on a drive, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DriveSpace {
    /// What the user can still fill.
    pub free: u64,
    pub total: u64,
    /// The same for all folders of one drive.
    pub drive: u64,
}

/// The space of the drive that `path` lies on. **May block for minutes** when a network drive does not answer.
///
/// # Errors
/// The path is not there, or the drive does not tell.
#[cfg(unix)]
pub fn drive_space(path: &Path) -> io::Result<DriveSpace> {
    // `statvfs` counts blocks with 32 bits on macOS, too few for a big NAS.
    #[cfg(target_os = "macos")]
    let (block, volume) = rustix::fs::statfs(path).map(|volume| (u64::from(volume.f_bsize), volume))?;
    #[cfg(not(target_os = "macos"))]
    let (block, volume) = rustix::fs::statvfs(path).map(|volume| (volume.f_frsize, volume))?;
    Ok(DriveSpace {
        free: volume.f_bavail.saturating_mul(block),
        total: volume.f_blocks.saturating_mul(block),
        drive: self::volume(&fs::metadata(path)?),
    })
}

// shortcut: unknown on Windows; needs a call of its own once that system is supported.
#[cfg(not(unix))]
pub fn drive_space(_: &Path) -> io::Result<DriveSpace> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Hands the content to the drive. The full sync of macOS would empty the cache of the drive for each file, which costs
/// milliseconds; NFO files and images can be made again.
#[cfg(unix)]
pub fn sync(file: &File) -> io::Result<()> {
    Ok(rustix::fs::fsync(file)?)
}

#[cfg(not(unix))]
pub fn sync(file: &File) -> io::Result<()> {
    file.sync_all()
}

/// Like [`sync`], but the content is on the medium afterwards, not only in the cache of the drive. For files that nobody
/// can make again.
#[cfg(unix)]
pub fn sync_fully(file: &File) -> io::Result<()> {
    use rustix::io::Errno;

    match file.sync_all() {
        // Network volumes may only know the plain one.
        Err(error)
            if matches!(
                Errno::from_io_error(&error),
                Some(Errno::NOTSUP | Errno::OPNOTSUPP | Errno::INVAL | Errno::NOTTY | Errno::NOSYS)
            ) =>
        {
            sync(file)
        }
        result => result,
    }
}

#[cfg(not(unix))]
pub fn sync_fully(file: &File) -> io::Result<()> {
    file.sync_all()
}

/// The whole file as the drive has it. macOS keeps files of network drives in memory, where a check would only compare
/// the memory with itself.
// shortcut: other systems may still answer from memory; needs their way once they are supported.
pub fn read_uncached(path: &Path) -> io::Result<Vec<u8>> {
    use std::io::Read as _;

    let mut file = open_uncached(path)?;
    let mut content = Vec::with_capacity(usize::try_from(file.metadata()?.len()).unwrap_or_default());
    file.read_to_end(&mut content)?;
    Ok(content)
}

pub fn open_uncached(path: &Path) -> io::Result<File> {
    let file = File::open(path)?;
    #[cfg(target_os = "macos")]
    rustix::fs::fcntl_nocache(&file, true)?;
    Ok(file)
}

/// Whether nobody has changed the file since. The time of the last change cannot be set by programs, unlike the other.
#[cfg(unix)]
pub fn is_untouched(before: &Metadata, now: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let facts =
        |file: &Metadata| (file.ino(), file.size(), file.mtime(), file.mtime_nsec(), file.ctime(), file.ctime_nsec());
    facts(before) == facts(now)
}

/// Not known here, so the content has to tell.
#[cfg(not(unix))]
pub fn is_untouched(_: &Metadata, _: &Metadata) -> bool {
    false
}

/// Whether the file has other names, which would keep the old content when this one is replaced.
#[cfg(unix)]
pub fn has_other_names(metadata: &Metadata) -> bool {
    std::os::unix::fs::MetadataExt::nlink(metadata) > 1
}

// shortcut: hard links are not seen on Windows; needs file ids once that system is supported.
#[cfg(not(unix))]
pub fn has_other_names(_: &Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_has_room_and_a_missing_one_says_so() {
        let space = drive_space(&std::env::temp_dir()).unwrap();
        assert!(0 < space.free && space.free < space.total && space.total > 1_000_000_000, "{space:?}");
        assert_eq!(drive_space(Path::new("/no/such/drive")).unwrap_err().kind(), io::ErrorKind::NotFound);
    }
}
