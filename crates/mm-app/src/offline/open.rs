//! Opens an offline library beside the normal app. It works on a copy in a temporary folder, and nothing can be changed.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use async_channel::Receiver;
use async_trait::async_trait;
use mm_domain::ids::Timestamp;
use mm_domain::metadata::Provider;
use mm_files::{DownloadedImage, FileError, ImageError, LibraryRoot};
use mm_providers::{MovieProvider, MovieSetProvider, OpenSubtitles, ProviderError, ShowProvider, Trakt};

use super::{About, LIBRARY, has_library, reduced};
use crate::backup::{LOOKS_FILE, copy_in};
use crate::consent::Consents;
use crate::settings::{KeychainError, SecretStore};
use crate::{App, AppEvent, Error, Result, Services, lock};

const TEMP_PREFIX: &str = "mediamanager-offline-";
/// Another process may just have made it and hold no lock yet.
const LEFT_AFTER: Duration = Duration::from_mins(1);

/// An offline library that is open.
pub(crate) struct Offline {
    folder: PathBuf,
    written: Timestamp,
}

impl Offline {
    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

impl App {
    /// Opens the offline library in `folder` to look at it. The folder itself is only read. Everything that would change
    /// the library, a media file or another computer fails, and jobs end as cancelled. Blocks shortly.
    ///
    /// # Errors
    /// [`Error::NoOfflineLibrary`], [`Error::DamagedOfflineLibrary`], [`Error::NewerDatabase`], [`Error::File`] when it
    /// cannot be read, or [`Error::DataFolder`] without room for the copy.
    pub fn open_offline(folder: &Path) -> Result<(Self, Receiver<AppEvent>)> {
        if !has_library(folder) {
            return Err(Error::NoOfflineLibrary);
        }
        remove_leftovers(&std::env::temp_dir(), LEFT_AFTER);
        let temporary = tempfile::Builder::new().prefix(TEMP_PREFIX).tempdir().map_err(Error::DataFolder)?;
        let data = temporary.path();
        let lock = lock::take(data)?;
        let damaged = |error| match error {
            Error::UnusableBackup | Error::Database(_) => Error::DamagedOfflineLibrary,
            error => error,
        };
        let (store, about) = copy_in(&folder.join(LIBRARY), data).map_err(damaged)?;
        let about = about.and_then(|about| serde_json::from_str::<About>(&about).ok());
        let about = about.ok_or(Error::DamagedOfflineLibrary)?;
        fs::write(data.join(LOOKS_FILE), about.looks).map_err(Error::DataFolder)?;
        // Somebody could have added a server or a command.
        let settings = store.settings().map_err(|error| damaged(error.into()))?;
        store.save_settings(&reduced(&settings))?;
        let offline = Offline { folder: folder.to_owned(), written: Timestamp(about.written) };
        let consents = Consents::load(data, data);
        let (mut app, events) =
            Self::build(data, lock, consents, store.read_only(), Box::new(Nowhere), Box::new(Nowhere), Some(offline))?;
        app.temporary = Mutex::new(Some(temporary));
        Ok((app, events))
    }

    /// When the open library was written if it is an offline library, which can only be read.
    #[must_use]
    pub fn offline_since(&self) -> Option<Timestamp> {
        self.core.offline.as_ref().map(|offline| offline.written)
    }

    /// Where the data of the app is, for what the UI keeps itself.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.core.folder
    }
}

/// What crashed processes left. Only own folders with our name that nobody holds the lock of.
fn remove_leftovers(parent: &Path, age: Duration) {
    let Ok(entries) = fs::read_dir(parent) else { return };
    for entry in entries.flatten() {
        let is_ours = entry.file_name().to_string_lossy().starts_with(TEMP_PREFIX);
        // Of the entry itself, so a link is none.
        let Some(metadata) = entry.metadata().ok().filter(|metadata| is_ours && metadata.is_dir()) else { continue };
        #[cfg(unix)]
        if std::os::unix::fs::MetadataExt::uid(&metadata) != rustix::process::geteuid().as_raw() {
            continue;
        }
        let is_old =
            metadata.modified().is_ok_and(|time| SystemTime::now().duration_since(time).is_ok_and(|a| a >= age));
        if !is_old {
            continue;
        }
        let Ok(_lock) = lock::take(&entry.path()) else { continue };
        if let Err(error) = fs::remove_dir_all(entry.path()) {
            tracing::debug!(%error, "an old temporary folder stays");
        }
    }
}

/// No provider, no internet, no trash and no keychain.
struct Nowhere;

fn refused<T>() -> std::result::Result<T, FileError> {
    Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied).into())
}

#[async_trait]
impl Services for Nowhere {
    fn movies(&self, _: &Provider, _: Option<&str>) -> Option<Arc<dyn MovieProvider>> {
        None
    }

    fn movie_sets(&self, _: &Provider, _: Option<&str>) -> Option<Arc<dyn MovieSetProvider>> {
        None
    }

    fn shows(&self, _: &Provider, _: Option<&str>) -> Option<Arc<dyn ShowProvider>> {
        None
    }

    fn trakt(&self, _: &str) -> std::result::Result<Trakt, ProviderError> {
        Err(ProviderError::Offline)
    }

    fn subtitles(&self, _: &str) -> std::result::Result<OpenSubtitles, ProviderError> {
        Err(ProviderError::Offline)
    }

    async fn download_subtitle(&self, _: &str) -> std::result::Result<Vec<u8>, ImageError> {
        Err(ImageError::InvalidUrl)
    }

    async fn download(&self, _: &str) -> std::result::Result<DownloadedImage, ImageError> {
        Err(ImageError::InvalidUrl)
    }

    fn write(&self, _: &LibraryRoot, _: &Path, _: &[u8]) -> std::result::Result<(), FileError> {
        refused()
    }

    fn place(&self, _: &LibraryRoot, _: &Path, _: &Path) -> std::result::Result<(), FileError> {
        refused()
    }

    fn move_to_trash(&self, _: &LibraryRoot, _: &Path) -> std::result::Result<(), FileError> {
        refused()
    }
}

impl SecretStore for Nowhere {
    fn get(&self, _: &str) -> std::result::Result<Option<String>, KeychainError> {
        Ok(None)
    }

    fn set(&self, _: &str, _: &str) -> std::result::Result<(), KeychainError> {
        Err(KeychainError)
    }

    fn remove(&self, _: &str) -> std::result::Result<(), KeychainError> {
        Err(KeychainError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_folders_of_ours_that_nobody_uses_are_leftovers() {
        let temp = tempfile::tempdir().unwrap();
        let folder = |name: &str| {
            let folder = temp.path().join(name);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("content"), "").unwrap();
            folder
        };
        let (left, used) = (folder("mediamanager-offline-a"), folder("mediamanager-offline-b"));
        let (other, target) = (folder("other"), folder("target"));
        let _lock = lock::take(&used).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, temp.path().join("mediamanager-offline-c")).unwrap();

        remove_leftovers(temp.path(), Duration::from_hours(1));
        assert!(left.exists(), "it may be a new one");
        remove_leftovers(temp.path(), Duration::ZERO);
        assert!(!left.exists() && used.join("content").exists());
        assert!(other.join("content").exists() && target.join("content").exists());
    }
}
