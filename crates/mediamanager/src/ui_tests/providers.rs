//! A metadata source without a network: it knows a movie for every name.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use mm_app::{DownloadedImage, FileError, ImageError, ImageKind, KeychainError, ProviderError, SearchQuery};
use mm_app::{SecretStore, Services};
use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::ids::LibraryId;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::movies::{MovieMetadata, SetMovie};
use mm_domain::music::{AlbumMetadata, ArtistMetadata};
use mm_domain::scraped::{
    MatchReason, MusicFacts, ScrapedAlbum, ScrapedArtist, ScrapedEpisode, ScrapedMovie, ScrapedMovieSet, ScrapedShow,
    SearchResult,
};
use mm_domain::tv::{AlternativeOrder, EpisodeMetadata, EpisodeNumber, EpisodeNumbers, OrderKind, ShowMetadata};
use mm_files::{Existing, LibraryRoot};
use mm_providers::{
    ArtworkTarget, MovieProvider, MovieSetProvider, MusicProvider, Numbering, OpenSubtitles, ScrapeLocale,
    ShowProvider, Trakt,
};

use time::macros::date;

use super::harness::start_on;
use super::movie::add_library;
use crate::app::backend;
use crate::ui::shell::Workspace;

#[derive(Clone, Default)]
pub struct World {
    /// Searching works, but nothing can be fetched.
    pub is_broken: Arc<AtomicBool>,
    /// The alternative order of the shows is another one than before.
    pub is_reordered: Arc<AtomicBool>,
    /// Fetching and writing take until this is `false` again.
    pub is_slow: Arc<AtomicBool>,
    /// Where Trakt is.
    pub trakt: Arc<Mutex<Option<String>>>,
    /// Where `OpenSubtitles.com` is.
    pub subtitles: Arc<Mutex<Option<String>>>,
    /// What went into the keychain.
    pub secrets: Arc<Mutex<Vec<(String, String)>>>,
}

/// An app without a library that asks this source.
pub fn start_with_source<'a>(
    folder: &Path,
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, World, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let world = World::default();
    let opening = backend::open_with(folder.join("data"), Box::new(world.clone()), Box::new(world.clone()));
    let mut opened = cx.foreground_executor.block_test(opening).unwrap();
    opened.settings.scan.ffprobe_path = Some(folder.join("no-ffprobe"));
    opened.settings.trailers.ytdlp_path = Some(folder.join("no-yt-dlp"));
    let (workspace, cx) = start_on(opened, cx);
    (workspace, world, cx)
}

/// A library of movies that nobody has matched yet, and the source for them.
pub fn matching_library<'a>(
    folder: &Path,
    names: &[&str],
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, LibraryId, World, &'a mut VisualTestContext) {
    let (workspace, world, cx) = start_with_source(folder, cx);
    let library = add_library(folder, names, cx);
    (workspace, library, world, cx)
}

impl SecretStore for World {
    fn get(&self, name: &str) -> Result<Option<String>, KeychainError> {
        Ok(Some(if name == "opensubtitles-login" { "ada word" } else { "key" }.to_owned()))
    }

    fn set(&self, name: &str, secret: &str) -> Result<(), KeychainError> {
        self.secrets.lock().unwrap().push((name.to_owned(), secret.to_owned()));
        Ok(())
    }

    fn remove(&self, _: &str) -> Result<(), KeychainError> {
        Ok(())
    }
}

#[async_trait]
impl Services for World {
    fn movies(&self, provider: &Provider, _: Option<&str>) -> Option<Arc<dyn MovieProvider>> {
        (*provider == Provider::Tmdb).then(|| Arc::new(self.clone()) as _)
    }

    fn movie_sets(&self, _: &Provider, _: Option<&str>) -> Option<Arc<dyn MovieSetProvider>> {
        Some(Arc::new(self.clone()))
    }

    fn shows(&self, provider: &Provider, _: Option<&str>) -> Option<Arc<dyn ShowProvider>> {
        (*provider == Provider::Tmdb).then(|| Arc::new(self.clone()) as _)
    }

    fn music(&self, provider: &Provider, _: Option<&str>) -> Option<Arc<dyn MusicProvider>> {
        (*provider == Provider::MusicBrainz).then(|| Arc::new(self.clone()) as _)
    }

    fn trakt(&self, app: &str) -> Result<Trakt, ProviderError> {
        let url = self.trakt.lock().unwrap().clone().ok_or(ProviderError::Offline)?;
        Trakt::at(app, &url, &url)
    }

    fn subtitles(&self, secrets: &str) -> Result<OpenSubtitles, ProviderError> {
        let url = self.subtitles.lock().unwrap().clone().ok_or(ProviderError::Offline)?;
        OpenSubtitles::at(secrets, &url)
    }

    /// The content is the link.
    async fn download_subtitle(&self, url: &str) -> Result<Vec<u8>, ImageError> {
        Ok(url.as_bytes().to_vec())
    }

    async fn download(&self, url: &str) -> Result<DownloadedImage, ImageError> {
        Ok(DownloadedImage { bytes: url.as_bytes().to_vec(), kind: ImageKind::Jpeg, width: 1, height: 1 })
    }

    fn write(&self, root: &LibraryRoot, path: &Path, content: &[u8]) -> Result<(), FileError> {
        self.wait();
        root.write(path, content, Existing::Replace)
    }

    fn place(&self, root: &LibraryRoot, path: &Path, source: &Path) -> Result<(), FileError> {
        self.write(root, path, &std::fs::read(source)?)
    }

    /// Nothing may reach the trash of whoever runs the tests.
    fn move_to_trash(&self, root: &LibraryRoot, path: &Path) -> Result<(), FileError> {
        let path = root.resolve(path)?;
        Ok(if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) }?)
    }
}

impl World {
    fn wait(&self) {
        while self.is_slow.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// The id is the name, so that a test can see which one was taken.
fn id(name: &str) -> ExternalId {
    ExternalId { provider: Provider::Tmdb, value: name.to_owned() }
}

#[async_trait]
impl MovieProvider for World {
    fn provider(&self) -> Provider {
        Provider::Tmdb
    }

    async fn search_movies(&self, query: &SearchQuery, _: &ScrapeLocale) -> Result<Vec<SearchResult>, ProviderError> {
        let result = |title: String, score, reasons| SearchResult {
            id: id(&title),
            title,
            original_title: None,
            year: query.year,
            overview: None,
            poster_url: None,
            score,
            reasons,
            music: None,
        };
        let same = result(query.title.clone(), 1., vec![MatchReason::SameTitle, MatchReason::YearFits]);
        let other = result(format!("{} Again", query.title), 0.5, vec![MatchReason::SimilarTitle]);
        Ok(vec![same, other])
    }

    async fn lookup_movie(&self, _: &ExternalId, _: &ScrapeLocale) -> Result<SearchResult, ProviderError> {
        Err(ProviderError::NotFound)
    }

    async fn movie(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<ScrapedMovie, ProviderError> {
        if self.is_broken.load(Ordering::Relaxed) {
            return Err(ProviderError::Offline);
        }
        self.wait();
        let metadata = MovieMetadata { title: id.value.clone(), ids: vec![id.clone()], ..MovieMetadata::default() };
        Ok(ScrapedMovie { metadata, artwork: self.movie_artwork(id, locale).await? })
    }

    async fn movie_artwork(&self, _: &ExternalId, _: &ScrapeLocale) -> Result<Vec<ArtworkCandidate>, ProviderError> {
        let poster = |number: u32| ArtworkCandidate {
            kind: ArtworkKind::Poster,
            provider: Provider::Tmdb,
            url: format!("https://images.test/{number}.jpg"),
            preview_url: None,
            width: None,
            height: None,
            language: None,
            votes: 0,
        };
        Ok(vec![poster(0), poster(1)])
    }
}

const GROUP: &str = "10000000-0000-0000-0000-000000000001";
const ARTIST: &str = "20000000-0000-0000-0000-000000000001";

/// Every album is the same one by the same artist, whatever its name is.
#[async_trait]
impl MusicProvider for World {
    fn provider(&self) -> Provider {
        Provider::MusicBrainz
    }

    async fn search_albums(&self, query: &SearchQuery) -> Result<Vec<SearchResult>, ProviderError> {
        use MatchReason::{LengthsFit, SameArtist, SameTitle, TracksFit, YearFits};
        let music = MusicFacts { artist: query.artist.clone(), tracks: Some(1), ..MusicFacts::default() };
        Ok(vec![SearchResult {
            id: ExternalId { provider: Provider::MusicBrainzReleaseGroup, value: GROUP.to_owned() },
            title: query.title.clone(),
            original_title: None,
            year: query.year,
            overview: None,
            poster_url: None,
            score: 1.,
            reasons: vec![SameTitle, SameArtist, TracksFit, LengthsFit, YearFits],
            music: Some(music),
        }])
    }

    async fn search_artists(&self, _: &SearchQuery) -> Result<Vec<SearchResult>, ProviderError> {
        Ok(Vec::new())
    }

    async fn album(
        &self,
        ids: &[ExternalId],
        query: &SearchQuery,
        _: &ScrapeLocale,
    ) -> Result<ScrapedAlbum, ProviderError> {
        if ids.is_empty() {
            return Err(ProviderError::UnsupportedId);
        }
        let ids = [(Provider::MusicBrainzReleaseGroup, GROUP), (Provider::MusicBrainzArtist, ARTIST)];
        let ids = ids.map(|(provider, value)| ExternalId { provider, value: value.to_owned() }).into();
        let metadata = AlbumMetadata { title: query.title.clone(), ids, ..AlbumMetadata::default() };
        Ok(ScrapedAlbum { metadata, ..ScrapedAlbum::default() })
    }

    async fn artist(&self, ids: &[ExternalId], _: &ScrapeLocale) -> Result<ScrapedArtist, ProviderError> {
        if ids.is_empty() {
            return Err(ProviderError::UnsupportedId);
        }
        let metadata = ArtistMetadata { name: "Foxes".to_owned(), ids: ids.to_vec(), ..ArtistMetadata::default() };
        Ok(ScrapedArtist { names: vec![metadata.name.clone()], metadata, ..ScrapedArtist::default() })
    }
}

/// Every set has a movie of 1901, one of 2001 and one without a date.
#[async_trait]
impl MovieSetProvider for World {
    async fn search_sets(
        &self,
        query: &SearchQuery,
        locale: &ScrapeLocale,
    ) -> Result<Vec<SearchResult>, ProviderError> {
        self.search_movies(query, locale).await
    }

    async fn movie_set(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<ScrapedMovieSet, ProviderError> {
        let movies = self.set_movies(id, locale).await?;
        Ok(ScrapedMovieSet { name: id.value.clone(), ids: vec![id.clone()], movies, ..ScrapedMovieSet::default() })
    }

    async fn set_movies(&self, _: &ExternalId, _: &ScrapeLocale) -> Result<Vec<SetMovie>, ProviderError> {
        let movie = |title: &str, release_date| SetMovie { id: id(title), title: title.to_owned(), release_date };
        Ok(vec![
            movie("first", Some(date!(1901 - 01 - 01))),
            movie("last", Some(date!(2001 - 01 - 01))),
            movie("someday", None),
        ])
    }
}

/// Every show has the episodes "One", "Two" and "Three" in season 1, and an order that starts with "Three".
#[async_trait]
impl ShowProvider for World {
    fn provider(&self) -> Provider {
        Provider::Tmdb
    }

    async fn search_shows(
        &self,
        query: &SearchQuery,
        locale: &ScrapeLocale,
    ) -> Result<Vec<SearchResult>, ProviderError> {
        self.search_movies(query, locale).await
    }

    async fn lookup_show(&self, _: &ExternalId, _: &ScrapeLocale) -> Result<SearchResult, ProviderError> {
        Err(ProviderError::NotFound)
    }

    async fn show(&self, show: &ExternalId, _: &ScrapeLocale) -> Result<ScrapedShow, ProviderError> {
        if self.is_broken.load(Ordering::Relaxed) {
            return Err(ProviderError::Offline);
        }
        let episode = |(title, episode): (&str, u32)| ScrapedEpisode {
            numbers: EpisodeNumbers { aired: Some(EpisodeNumber { season: 1, episode }), ..EpisodeNumbers::default() },
            metadata: EpisodeMetadata { title: title.to_owned(), ids: vec![id(title)], ..EpisodeMetadata::default() },
            artwork: Vec::new(),
        };
        Ok(ScrapedShow {
            metadata: ShowMetadata { title: show.value.clone(), ids: vec![show.clone()], ..ShowMetadata::default() },
            episodes: [("One", 1), ("Two", 2), ("Three", 3)].map(episode).into(),
            ..ScrapedShow::default()
        })
    }

    async fn orders(&self, _: &ExternalId) -> Result<Vec<AlternativeOrder>, ProviderError> {
        let name = "Box".to_owned();
        Ok(vec![AlternativeOrder { provider: Provider::Tmdb, id: "box".to_owned(), name, kind: OrderKind::Dvd }])
    }

    async fn numbering(&self, _: &ExternalId, _: &str) -> Result<Numbering, ProviderError> {
        let place = |(title, episode): (&str, u32)| (title.to_owned(), EpisodeNumber { season: 1, episode });
        let order = if self.is_reordered.load(Ordering::Relaxed) {
            [("Two", 1), ("One", 2), ("Three", 3)]
        } else {
            [("Three", 1), ("One", 2), ("Two", 3)]
        };
        Ok(Numbering { seasons: Vec::new(), episodes: order.map(place).into() })
    }

    async fn show_artwork(
        &self,
        _: &ExternalId,
        _: ArtworkTarget,
        _: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError> {
        Ok(Vec::new())
    }
}
