//! The world outside of the app: metadata providers, images from the internet and the trash.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use mm_domain::metadata::Provider;
use mm_domain::settings::Settings;
use mm_files::{DownloadedImage, Existing, FileError, ImageDownloader, ImageError, LibraryRoot};
use mm_providers::{MovieProvider, MovieSetProvider, ProviderError, ShowProvider, Tmdb, TvMaze};

use crate::app::Core;
use crate::settings::secret_name;

/// Everything use cases need from outside, so that tests and the demo mode can replace it.
///
/// `None` for a provider means that it does not exist, or that it needs a key and there is none.
#[async_trait]
pub trait Services: Send + Sync {
    fn movies(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn MovieProvider>>;

    fn movie_sets(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn MovieSetProvider>>;

    fn shows(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn ShowProvider>>;

    /// # Errors
    /// The link is not allowed, the server fails, or the answer is no image.
    async fn download(&self, url: &str) -> Result<DownloadedImage, ImageError>;

    /// Writes a file; the one it replaces goes to the trash.
    ///
    /// # Errors
    /// The path is not inside the root, or the disk refuses it. The old file is still there or in the trash then.
    fn write(&self, root: &LibraryRoot, path: &Path, content: &[u8]) -> Result<(), FileError> {
        root.write(path, content, Existing::Trash)
    }

    /// # Errors
    /// Nothing is there, or the volume has no trash. Nothing is deleted then.
    fn move_to_trash(&self, root: &LibraryRoot, path: &Path) -> Result<(), FileError> {
        root.move_to_trash(path)
    }
}

/// The real providers. Each lives as long as its key, because its clones share one rate limit.
pub(crate) struct Online {
    tmdb: Mutex<Option<(String, Tmdb)>>,
    tvmaze: TvMaze,
    images: ImageDownloader,
}

impl Online {
    pub fn new() -> Result<Self, ImageError> {
        Ok(Self { tmdb: Mutex::default(), tvmaze: TvMaze::default(), images: ImageDownloader::new()? })
    }

    fn tmdb(&self, provider: &Provider, key: Option<&str>) -> Option<Tmdb> {
        let key = key.filter(|_| *provider == Provider::Tmdb)?;
        let mut current = self.tmdb.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, tmdb)) = current.as_ref().filter(|(known, _)| known == key) {
            return Some(tmdb.clone());
        }
        let tmdb = Tmdb::new(key).ok()?;
        *current = Some((key.to_owned(), tmdb.clone()));
        Some(tmdb)
    }
}

#[async_trait]
impl Services for Online {
    fn movies(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn MovieProvider>> {
        self.tmdb(provider, key).map(|tmdb| Arc::new(tmdb) as _)
    }

    fn movie_sets(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn MovieSetProvider>> {
        self.tmdb(provider, key).map(|tmdb| Arc::new(tmdb) as _)
    }

    fn shows(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn ShowProvider>> {
        if *provider == Provider::Tvmaze {
            return Some(Arc::new(self.tvmaze.clone()));
        }
        self.tmdb(provider, key).map(|tmdb| Arc::new(tmdb) as _)
    }

    async fn download(&self, url: &str) -> Result<DownloadedImage, ImageError> {
        self.images.download(url).await
    }
}

/// Which providers to ask, the preferred one first. Those without a key and those that do not exist yet are left out.
impl Core {
    pub fn movie_provider(&self, settings: &Settings) -> Result<Arc<dyn MovieProvider>, ProviderError> {
        let find = |provider: &Provider| self.services.movies(provider, self.key_of(provider).as_deref());
        settings.scrape.movie_providers.iter().find_map(find).ok_or(ProviderError::MissingKey)
    }

    pub fn show_provider(&self, settings: &Settings) -> Result<Arc<dyn ShowProvider>, ProviderError> {
        let find = |provider: &Provider| self.services.shows(provider, self.key_of(provider).as_deref());
        settings.scrape.tv_providers.iter().find_map(find).ok_or(ProviderError::MissingKey)
    }

    pub fn set_provider(&self, settings: &Settings) -> Result<Arc<dyn MovieSetProvider>, ProviderError> {
        let find = |provider: &Provider| self.services.movie_sets(provider, self.key_of(provider).as_deref());
        settings.scrape.movie_providers.iter().find_map(find).ok_or(ProviderError::MissingKey)
    }

    pub fn movie_artwork_providers(&self, settings: &Settings) -> Vec<Arc<dyn MovieProvider>> {
        let find = |provider: &Provider| self.services.movies(provider, self.key_of(provider).as_deref());
        settings.scrape.artwork_providers.iter().filter_map(find).collect()
    }

    /// The metadata providers help out, so that there are images without any key.
    pub fn show_artwork_providers(&self, settings: &Settings) -> Vec<Arc<dyn ShowProvider>> {
        let scrape = &settings.scrape;
        let mut names: Vec<&Provider> = Vec::new();
        for name in scrape.artwork_providers.iter().chain(&scrape.tv_providers) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names.into_iter().filter_map(|name| self.services.shows(name, self.key_of(name).as_deref())).collect()
    }

    /// The cause of a failure is in the log already.
    fn key_of(&self, provider: &Provider) -> Option<String> {
        // Asking the keychain can bring up a dialog of the system.
        if *provider == Provider::Tvmaze { None } else { self.secrets.get(&secret_name(provider)).unwrap_or(None) }
    }
}
