//! Where ffprobe is. A GUI app on macOS gets a minimal `PATH`, so the Homebrew folders are searched too.

use std::env;
use std::path::{Path, PathBuf};

const NAME: &str = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
const INSTALL_DIRS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

pub fn find(configured: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = configured {
        return is_executable(path).then(|| path.to_path_buf());
    }
    let search = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&search)
        // A relative entry would run whatever lies in the current folder.
        .filter(|dir| dir.is_absolute())
        .chain(INSTALL_DIRS.iter().map(PathBuf::from))
        .map(|dir| dir.join(NAME))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else { return false };
    #[cfg(unix)]
    let executable = std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let executable = true;
    metadata.is_file() && executable
}
