//! The world outside of the app: metadata providers, images from the internet and the trash.

use std::fs::File;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use mm_domain::metadata::Provider;
use mm_domain::settings::Settings;
use mm_files::{DownloadedImage, Existing, FileError, ImageDownloader, ImageError, LibraryRoot, SubtitleDownloader};
use mm_providers::{
    ArtworkProvider, Discogs, FanartTv, MovieProvider, MovieSetProvider, MusicBrainz, MusicProvider, Omdb,
    OpenSubtitles, ProviderError, RatingProvider, ShowProvider, TheAudioDb, Tmdb, Trakt, TvMaze, Tvdb,
};

use crate::app::Core;
use crate::settings::secret_name;

/// It answers sooner when fewer ask.
const BUSY_PAUSE: Duration = Duration::from_mins(3);

/// Everything use cases need from outside, so that tests and the demo mode can replace it.
///
/// `None` for a provider means that it does not exist, or that it needs a key and there is none.
#[async_trait]
pub trait Services: Send + Sync {
    fn movies(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn MovieProvider>>;

    fn movie_sets(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn MovieSetProvider>>;

    fn shows(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn ShowProvider>>;

    /// Sources of albums and artists. `MusicBrainz` and `TheAudioDB` need no key.
    fn music(&self, _provider: &Provider, _key: Option<&str>) -> Option<Arc<dyn MusicProvider>> {
        None
    }

    /// Those that have nothing but images.
    fn artwork(&self, _provider: &Provider, _key: Option<&str>) -> Option<Arc<dyn ArtworkProvider>> {
        None
    }

    /// Those that have nothing but ratings.
    fn ratings(&self, _provider: &Provider, _key: Option<&str>) -> Option<Arc<dyn RatingProvider>> {
        None
    }

    /// How long a long job rests when one of them has too much to do.
    fn busy_pause(&self) -> Duration {
        BUSY_PAUSE
    }

    /// # Errors
    /// The text is no app key of Trakt.
    fn trakt(&self, app: &str) -> Result<Trakt, ProviderError> {
        Trakt::new(app)
    }

    /// `secrets` as for [`OpenSubtitles::new`].
    ///
    /// # Errors
    /// There is no key.
    fn subtitles(&self, secrets: &str) -> Result<OpenSubtitles, ProviderError> {
        OpenSubtitles::new(secrets)
    }

    /// # Errors
    /// The link is not allowed, the server fails, or the answer is no subtitle.
    async fn download_subtitle(&self, url: &str) -> Result<Vec<u8>, ImageError>;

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

    /// Like [`Self::write`], with a copy of `source`.
    ///
    /// # Errors
    /// The same.
    fn place(&self, root: &LibraryRoot, path: &Path, source: &Path) -> Result<(), FileError> {
        root.write_from(path, &mut File::open(source)?, Existing::Trash)
    }

    /// # Errors
    /// Nothing is there, or the volume has no trash. Nothing is deleted then.
    fn move_to_trash(&self, root: &LibraryRoot, path: &Path) -> Result<(), FileError> {
        root.move_to_trash(path)
    }
}

/// A provider with the key it was made for.
struct Keyed<T>(Provider, Mutex<Option<(String, T)>>);

impl<T: Clone> Keyed<T> {
    fn new(provider: Provider) -> Self {
        Self(provider, Mutex::default())
    }

    fn get(&self, provider: &Provider, key: Option<&str>, create: fn(&str) -> Result<T, ProviderError>) -> Option<T> {
        let key = key.filter(|_| *provider == self.0)?;
        let mut current = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, known)) = current.as_ref().filter(|(known, _)| known == key) {
            return Some(known.clone());
        }
        let new = create(key).ok()?;
        *current = Some((key.to_owned(), new.clone()));
        Some(new)
    }
}

/// The real providers. Each lives as long as its key, because its clones share one rate limit.
pub(crate) struct Online {
    tmdb: Keyed<Tmdb>,
    tvdb: Keyed<Tvdb>,
    fanart: Keyed<FanartTv>,
    omdb: Keyed<Omdb>,
    tvmaze: TvMaze,
    /// One for the whole app, as it counts the requests.
    musicbrainz: MusicBrainz,
    theaudiodb: Keyed<TheAudioDb>,
    discogs: Keyed<Discogs>,
    images: ImageDownloader,
    /// The provider is only a name for its key.
    opensubtitles: Keyed<OpenSubtitles>,
    subtitles: SubtitleDownloader,
}

impl Online {
    pub fn new() -> Result<Self, ImageError> {
        Ok(Self {
            tmdb: Keyed::new(Provider::Tmdb),
            tvdb: Keyed::new(Provider::Tvdb),
            fanart: Keyed::new(Provider::FanartTv),
            omdb: Keyed::new(Provider::Omdb),
            tvmaze: TvMaze::default(),
            musicbrainz: MusicBrainz::default(),
            theaudiodb: Keyed::new(Provider::TheAudioDb),
            discogs: Keyed::new(Provider::Discogs),
            images: ImageDownloader::new()?,
            opensubtitles: Keyed::new(Provider::Other(String::new())),
            subtitles: SubtitleDownloader::new()?,
        })
    }
}

#[async_trait]
impl Services for Online {
    fn movies(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn MovieProvider>> {
        if let Some(tvdb) = self.tvdb.get(provider, key, Tvdb::new) {
            return Some(Arc::new(tvdb));
        }
        self.tmdb.get(provider, key, Tmdb::new).map(|tmdb| Arc::new(tmdb) as _)
    }

    fn movie_sets(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn MovieSetProvider>> {
        self.tmdb.get(provider, key, Tmdb::new).map(|tmdb| Arc::new(tmdb) as _)
    }

    fn shows(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn ShowProvider>> {
        if *provider == Provider::Tvmaze {
            return Some(Arc::new(self.tvmaze.clone()));
        }
        if let Some(tvdb) = self.tvdb.get(provider, key, Tvdb::new) {
            return Some(Arc::new(tvdb));
        }
        self.tmdb.get(provider, key, Tmdb::new).map(|tmdb| Arc::new(tmdb) as _)
    }

    fn music(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn MusicProvider>> {
        if *provider == Provider::MusicBrainz {
            return Some(Arc::new(self.musicbrainz.clone()));
        }
        if let Some(discogs) = self.discogs.get(provider, key, Discogs::new) {
            return Some(Arc::new(discogs));
        }
        // It works without an own key.
        let theaudiodb = self.theaudiodb.get(provider, Some(key.unwrap_or_default()), |key| TheAudioDb::new(Some(key)));
        theaudiodb.map(|source| Arc::new(source) as _)
    }

    fn artwork(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn ArtworkProvider>> {
        self.fanart.get(provider, key, FanartTv::new).map(|fanart| Arc::new(fanart) as _)
    }

    fn ratings(&self, provider: &Provider, key: Option<&str>) -> Option<Arc<dyn RatingProvider>> {
        self.omdb.get(provider, key, Omdb::new).map(|omdb| Arc::new(omdb) as _)
    }

    fn subtitles(&self, secrets: &str) -> Result<OpenSubtitles, ProviderError> {
        let known = self.opensubtitles.get(&self.opensubtitles.0, Some(secrets), OpenSubtitles::new);
        known.ok_or(ProviderError::RejectedKey)
    }

    async fn download_subtitle(&self, url: &str) -> Result<Vec<u8>, ImageError> {
        self.subtitles.download(url).await
    }

    async fn download(&self, url: &str) -> Result<DownloadedImage, ImageError> {
        self.images.download(url).await
    }
}

impl Core {
    /// The main source of movies.
    pub fn movie_provider(&self, settings: &Settings) -> Result<Arc<dyn MovieProvider>, ProviderError> {
        let find = |provider: &Provider| self.services.movies(provider, self.key_of(provider).as_deref());
        settings.scrape.movie_providers.iter().find_map(find).ok_or(ProviderError::MissingKey)
    }

    /// The main source of shows.
    pub fn show_provider(&self, settings: &Settings) -> Result<Arc<dyn ShowProvider>, ProviderError> {
        let find = |provider: &Provider| self.services.shows(provider, self.key_of(provider).as_deref());
        settings.scrape.tv_providers.iter().find_map(find).ok_or(ProviderError::MissingKey)
    }

    /// Only TMDB has sets, also when the movies come from elsewhere.
    pub fn set_provider(&self) -> Result<Arc<dyn MovieSetProvider>, ProviderError> {
        let key = self.key_of(&Provider::Tmdb);
        self.services.movie_sets(&Provider::Tmdb, key.as_deref()).ok_or(ProviderError::MissingKey)
    }

    /// The cause of a failure is in the log already.
    pub fn key_of(&self, provider: &Provider) -> Option<String> {
        // Asking the keychain can bring up a dialog of the system.
        if matches!(provider, Provider::Tvmaze | Provider::MusicBrainz) {
            None
        } else {
            self.secrets.get(&secret_name(provider)).unwrap_or(None)
        }
    }
}
