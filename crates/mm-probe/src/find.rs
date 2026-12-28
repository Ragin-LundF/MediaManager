//! Where a program is. A GUI app on macOS gets a minimal `PATH`, so the Homebrew folders are searched too.

use std::env;
use std::path::{Path, PathBuf};

const INSTALL_DIRS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// The configured program, else the one with this name on `PATH` or in the usual install folders. A configured path that
/// does not work is not replaced.
#[must_use]
pub fn find_program(name: &str, configured: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = configured {
        return is_executable(path).then(|| path.to_path_buf());
    }
    let name = format!("{name}{}", env::consts::EXE_SUFFIX);
    program_folders().into_iter().map(|dir| dir.join(&name)).find(|candidate| is_executable(candidate))
}

/// Where programs of the user are.
#[must_use]
pub fn program_folders() -> Vec<PathBuf> {
    let search = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&search)
        // A relative entry would run whatever lies in the current folder.
        .filter(|dir| dir.is_absolute())
        .chain(INSTALL_DIRS.iter().map(PathBuf::from))
        .collect()
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else { return false };
    #[cfg(unix)]
    let executable = std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let executable = true;
    metadata.is_file() && executable
}
