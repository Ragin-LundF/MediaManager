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

#[cfg(unix)]
pub fn volume(metadata: &Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::dev(metadata)
}

#[cfg(not(unix))]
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
