//! Where the library, thumbnails and view settings are.

use std::path::{Path, PathBuf};

/// Another folder for the data of the app, for trying things out without touching the real library.
const VARIABLE: &str = "MEDIAMANAGER_DATA";
/// Next to the app it holds all data, e.g. on an external drive. The user creates it.
const PORTABLE: &str = "MediaManager-Data";

/// A folder next to the app that is not used. It can come from anybody who can write there, e.g. with a download.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// The user has not agreed to it on this computer.
    Unconfirmed(PathBuf),
    /// It belongs to somebody else.
    Foreign(PathBuf),
}

/// The folder of the environment, the portable one, or that of the user.
pub fn data_folder() -> Result<PathBuf, Refused> {
    if let Some(folder) = std::env::var_os(VARIABLE).filter(|folder| !folder.is_empty()) {
        return Ok(PathBuf::from(folder));
    }
    if cfg!(test) {
        unreachable!("a test must not touch the library of the user");
    }
    // Without links: a call through a link in another folder means the same data.
    let program = std::env::current_exe().and_then(|program| program.canonicalize());
    if let Some(folder) = program.ok().and_then(|program| portable(&program)) {
        return confirmed(folder.clone(), &config_folder(&folder));
    }
    let home = std::env::home_dir().unwrap_or_default();
    Ok(if cfg!(target_os = "macos") {
        home.join("Library/Application Support/MediaManager")
    } else {
        home.join(".local/share/mediamanager")
    })
}

/// Where it is stored what the user has allowed: never with the data. Tests have their own one beside `data`.
pub fn config_folder(data: &Path) -> PathBuf {
    if cfg!(test) {
        return data.with_extension("config");
    }
    let home = std::env::home_dir().unwrap_or_default();
    if cfg!(target_os = "macos") {
        return home.join("Library/Preferences/MediaManager");
    }
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|folder| folder.is_absolute());
    config.unwrap_or_else(|| home.join(".config")).join("mediamanager")
}

/// From now on the folder next to the app is used.
pub fn confirm_folder(data: &Path) -> mm_app::Result<()> {
    mm_app::confirm_folder(&config_folder(data), data)
}

fn confirmed(folder: PathBuf, config: &Path) -> Result<PathBuf, Refused> {
    match mm_app::is_folder_confirmed(config, &folder) {
        Ok(true) => Ok(folder),
        Ok(false) => Err(Refused::Unconfirmed(folder)),
        Err(_) => Err(Refused::Foreign(folder)),
    }
}

/// For a bundle, "next to the app" is next to the bundle. Without links, so that the user sees the real place.
fn portable(program: &Path) -> Option<PathBuf> {
    let bundle = program.ancestors().find(|folder| folder.extension().is_some_and(|name| name == "app"));
    let folder = bundle.unwrap_or(program).parent()?.join(PORTABLE).canonicalize().ok()?;
    folder.is_dir().then_some(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_next_to_the_app_makes_it_portable() {
        let drive = tempfile::tempdir().unwrap();
        let drive = drive.path().canonicalize().unwrap();
        let bundled = drive.join("MediaManager.app/Contents/MacOS/MediaManager");
        let plain = drive.join("MediaManager");
        assert_eq!((portable(&bundled), portable(&plain)), (None, None));
        let data = drive.join(PORTABLE);
        std::fs::write(&data, "").unwrap();
        assert_eq!(portable(&plain), None, "only a folder");
        std::fs::remove_file(&data).unwrap();
        std::fs::create_dir(&data).unwrap();
        assert_eq!((portable(&bundled), portable(&plain)), (Some(data.clone()), Some(data)));
    }

    #[test]
    fn a_portable_folder_is_used_only_after_the_user_agreed() {
        let drive = tempfile::tempdir().unwrap();
        let data = drive.path().join(PORTABLE);
        std::fs::create_dir(&data).unwrap();
        let used = || confirmed(data.clone(), &config_folder(&data));
        assert_eq!(used(), Err(Refused::Unconfirmed(data.clone())));
        confirm_folder(&data).unwrap();
        assert_eq!(used(), Ok(data.clone()));
        assert_eq!(std::fs::read_dir(&data).unwrap().count(), 0, "the folder cannot say that itself");
    }
}
