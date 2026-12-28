//! What every provider offers. Ids of other providers work wherever the provider can look them up.

use async_trait::async_trait;
use mm_domain::artwork::ArtworkCandidate;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::movies::SetMovie;
use mm_domain::scraped::{ScrapedMovie, ScrapedMovieSet, ScrapedShow, SearchResult};
use mm_domain::settings::ScrapeSettings;
use mm_domain::tv::EpisodeNumber;

use crate::error::ProviderError;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchQuery {
    pub title: String,
    pub year: Option<u16>,
    /// Length of the movie, or of one episode.
    pub runtime_minutes: Option<u32>,
}

/// In which language and for which country metadata is wanted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrapeLocale {
    pub language: String,
    /// Used field by field where the provider has no text in `language`.
    pub fallback_language: String,
    pub certification_country: String,
}

impl ScrapeLocale {
    #[must_use]
    pub fn new(library_language: &str, settings: &ScrapeSettings) -> Self {
        Self {
            language: library_language.to_owned(),
            fallback_language: settings.fallback_language.clone(),
            certification_country: settings.certification_country.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtworkTarget {
    Show,
    Season(u32),
    Episode(EpisodeNumber),
}

/// Search results come best first. Artwork comes in order of preference per kind: language first, then rating.
#[async_trait]
pub trait MovieProvider: Send + Sync {
    fn provider(&self) -> Provider;

    async fn search_movies(
        &self,
        query: &SearchQuery,
        locale: &ScrapeLocale,
    ) -> Result<Vec<SearchResult>, ProviderError>;

    /// The one movie with this id, e.g. to show what an id typed by the user means.
    async fn lookup_movie(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<SearchResult, ProviderError>;

    async fn movie(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<ScrapedMovie, ProviderError>;

    async fn movie_artwork(
        &self,
        id: &ExternalId,
        locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError>;
}

#[async_trait]
pub trait MovieSetProvider: Send + Sync {
    async fn search_sets(&self, query: &SearchQuery, locale: &ScrapeLocale)
    -> Result<Vec<SearchResult>, ProviderError>;

    async fn movie_set(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<ScrapedMovieSet, ProviderError>;

    /// All movies of the set, with a single request.
    async fn set_movies(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<Vec<SetMovie>, ProviderError>;
}

#[async_trait]
pub trait ShowProvider: Send + Sync {
    fn provider(&self) -> Provider;

    async fn search_shows(
        &self,
        query: &SearchQuery,
        locale: &ScrapeLocale,
    ) -> Result<Vec<SearchResult>, ProviderError>;

    /// The one show with this id, e.g. to show what an id typed by the user means.
    async fn lookup_show(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<SearchResult, ProviderError>;

    /// The show with all seasons and episodes.
    async fn show(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<ScrapedShow, ProviderError>;

    async fn show_artwork(
        &self,
        id: &ExternalId,
        target: ArtworkTarget,
        locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError>;
}
