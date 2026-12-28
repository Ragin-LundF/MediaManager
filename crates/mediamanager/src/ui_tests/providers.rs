//! A metadata source without a network: it knows a movie for every name.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use mm_app::{DownloadedImage, FileError, ImageError, ImageKind, KeychainError, ProviderError, SearchQuery};
use mm_app::{SecretStore, Services};
use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::ids::LibraryId;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::movies::{MovieMetadata, SetMovie};
use mm_domain::scraped::{MatchReason, ScrapedMovie, ScrapedMovieSet, SearchResult};
use mm_files::{Existing, LibraryRoot};
use mm_providers::{MovieProvider, MovieSetProvider, ScrapeLocale, ShowProvider};

use time::macros::date;

use super::harness::start_on;
use super::movie::add_library;
use crate::app::backend;
use crate::ui::shell::Workspace;

#[derive(Clone, Default)]
pub struct World {
    /// Searching works, but nothing can be fetched.
    pub is_broken: Arc<AtomicBool>,
    /// Fetching takes until this is `false` again.
    pub is_slow: Arc<AtomicBool>,
}

/// A library of movies that nobody has matched yet, and the source for them.
pub fn matching_library<'a>(
    folder: &Path,
    names: &[&str],
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, LibraryId, World, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let world = World::default();
    let opening = backend::open_with(folder.join("data"), Box::new(Key), Box::new(world.clone()));
    let mut opened = cx.foreground_executor.block_test(opening).unwrap();
    opened.settings.scan.ffprobe_path = Some(folder.join("no-ffprobe"));
    let (workspace, cx) = start_on(opened, cx);
    let library = add_library(folder, names, cx);
    (workspace, library, world, cx)
}

struct Key;

impl SecretStore for Key {
    fn get(&self, _: &str) -> Result<Option<String>, KeychainError> {
        Ok(Some("key".to_owned()))
    }

    fn set(&self, _: &str, _: &str) -> Result<(), KeychainError> {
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

    fn shows(&self, _: &Provider, _: Option<&str>) -> Option<Arc<dyn ShowProvider>> {
        None
    }

    async fn download(&self, url: &str) -> Result<DownloadedImage, ImageError> {
        Ok(DownloadedImage { bytes: url.as_bytes().to_vec(), kind: ImageKind::Jpeg, width: 1, height: 1 })
    }

    fn write(&self, root: &LibraryRoot, path: &Path, content: &[u8]) -> Result<(), FileError> {
        root.write(path, content, Existing::Replace)
    }

    /// Nothing may reach the trash of whoever runs the tests.
    fn move_to_trash(&self, root: &LibraryRoot, path: &Path) -> Result<(), FileError> {
        Ok(std::fs::remove_file(root.resolve(path)?)?)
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
        while self.is_slow.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(1));
        }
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
