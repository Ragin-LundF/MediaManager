//! What metadata providers return.

use crate::artwork::ArtworkCandidate;
use crate::metadata::ExternalId;
use crate::movies::MovieMetadata;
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
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScrapedMovie {
    pub metadata: MovieMetadata,
    pub artwork: Vec<ArtworkCandidate>,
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
