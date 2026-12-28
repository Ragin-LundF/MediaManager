//! What metadata providers return.

use crate::artwork::ArtworkCandidate;
use crate::metadata::ExternalId;
use crate::movies::{MovieMetadata, SetMovie};
use crate::tv::{EpisodeMetadata, EpisodeNumbers, SeasonMetadata, ShowMetadata};

/// A movie or show found by a search.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchResult {
    pub id: ExternalId,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<u16>,
    pub overview: Option<String>,
    pub poster_url: Option<String>,
    /// How well it fits the search, 0 to 1.
    pub score: f32,
    /// Why it got this score, title first. Empty for an item looked up by id.
    pub reasons: Vec<MatchReason>,
}

/// One finding about a search result; the UI has a text for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MatchReason {
    /// Title or original title are the same, apart from spelling (case, umlauts, a leading article).
    SameTitle,
    /// The searched title is one of its titles in other countries.
    SameAlternativeTitle,
    SimilarTitle,
    TitleDiffers,
    YearFits,
    /// One year apart, as with a premiere at the end of a year.
    YearClose,
    YearDiffers,
    RuntimeFits,
    RuntimeDiffers,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScrapedMovie {
    pub metadata: MovieMetadata,
    pub artwork: Vec<ArtworkCandidate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScrapedMovieSet {
    pub name: String,
    pub plot: Option<String>,
    pub ids: Vec<ExternalId>,
    pub artwork: Vec<ArtworkCandidate>,
    /// All of the collection, also those not released yet.
    pub movies: Vec<SetMovie>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScrapedShow {
    pub metadata: ShowMetadata,
    pub artwork: Vec<ArtworkCandidate>,
    pub seasons: Vec<ScrapedSeason>,
    pub episodes: Vec<ScrapedEpisode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScrapedSeason {
    pub number: u32,
    pub metadata: SeasonMetadata,
    pub artwork: Vec<ArtworkCandidate>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScrapedEpisode {
    pub numbers: EpisodeNumbers,
    pub metadata: EpisodeMetadata,
    pub artwork: Vec<ArtworkCandidate>,
}
