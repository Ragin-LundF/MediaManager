//! What every provider offers. Ids of other providers work wherever the provider can look them up.

use std::collections::HashMap;

use async_trait::async_trait;
use mm_domain::artwork::ArtworkCandidate;
use mm_domain::metadata::{ExternalId, Provider, Rating};
use mm_domain::movies::SetMovie;
use mm_domain::scraped::{ScrapedMovie, ScrapedMovieSet, ScrapedShow, SearchResult};
use mm_domain::settings::ScrapeSettings;
use mm_domain::tv::{AlternativeOrder, EpisodeNumber};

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

    /// The place of an image with text in this language among others: the lower the better, 3 is a foreign one.
    pub(crate) fn rank(&self, language: Option<&str>) -> u8 {
        match language {
            Some(language) if language == self.language => 0,
            Some(language) if language == self.fallback_language => 1,
            None => 2,
            Some(_) => 3,
        }
    }
}

/// How a show is numbered in an alternative order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Numbering {
    /// Those with a name of their own.
    pub seasons: Vec<(u32, String)>,
    /// By the id of the episode at the provider.
    pub episodes: HashMap<String, EpisodeNumber>,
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

    /// The orders of its episodes besides the usual one. Only few sources have some.
    async fn orders(&self, _id: &ExternalId) -> Result<Vec<AlternativeOrder>, ProviderError> {
        Ok(Vec::new())
    }

    /// `order`: the id of one of [`Self::orders`].
    async fn numbering(&self, _id: &ExternalId, _order: &str) -> Result<Numbering, ProviderError> {
        Err(ProviderError::NotFound)
    }

    async fn show_artwork(
        &self,
        id: &ExternalId,
        target: ArtworkTarget,
        locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError>;
}

/// A source of images only. It takes whichever of the ids it knows and fails with `UnsupportedId` without one. The images
/// come in order of preference per kind, those with text in a foreign language are left out.
#[async_trait]
pub trait ArtworkProvider: Send + Sync {
    async fn movie_artwork(
        &self,
        ids: &[ExternalId],
        locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError>;

    /// `name` is that of the set, to tell it from a movie with the same id.
    async fn set_artwork(
        &self,
        name: &str,
        ids: &[ExternalId],
        locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError>;

    /// The images of the show and its seasons; all else stays empty.
    async fn show_artwork(&self, ids: &[ExternalId], locale: &ScrapeLocale) -> Result<ScrapedShow, ProviderError>;
}

/// A source of ratings only.
#[async_trait]
pub trait RatingProvider: Send + Sync {
    /// Of a movie or show, by its id at IMDb. Empty when nobody rated it.
    async fn ratings(&self, imdb: &str) -> Result<Vec<Rating>, ProviderError>;
}
