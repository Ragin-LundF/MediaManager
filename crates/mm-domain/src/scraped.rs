//! What metadata providers return.

use crate::artwork::ArtworkCandidate;
use crate::metadata::ExternalId;
use crate::movies::{MovieMetadata, SetMovie};
use crate::music::{AlbumMetadata, ArtistMetadata};
use crate::tv::{EpisodeMetadata, EpisodeNumbers, SeasonMetadata, ShowMetadata};

/// A movie, show, album or artist found by a search.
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
    /// Only for albums and artists.
    pub music: Option<MusicFacts>,
}

/// What tells albums of the same name apart, and artists of the same name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MusicFacts {
    /// Of an album.
    pub artist: Option<String>,
    /// What the source writes to tell it from others: "1960s band from the UK".
    pub note: Option<String>,
    pub kinds: Vec<AlbumKind>,
    /// Of the edition that fits best, as far as its tracks were looked at.
    pub tracks: Option<u32>,
    pub discs: Option<u32>,
    /// Country of an artist, as a code of two letters or a name.
    pub country: Option<String>,
    /// "Dawn (Limited Edition)", so that two editions do not get the same folder. Only offered to the user.
    pub edition_title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlbumKind {
    Album,
    Single,
    Ep,
    Live,
    Compilation,
    Soundtrack,
    Remix,
    /// Demos, interviews, audio books and the like.
    Other,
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
    /// Of an album.
    SameArtist,
    ArtistDiffers,
    /// An edition has as many tracks on as many discs.
    TracksFit,
    TracksDiffer,
    /// The lengths of the tracks are those of the files.
    LengthsFit,
    LengthsDiffer,
    /// Nobody knows the lengths, but every track has the title of the file.
    TrackTitlesFit,
    /// Most tracks have quite other titles than the files.
    TrackTitlesDiffer,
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

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScrapedAlbum {
    pub metadata: AlbumMetadata,
    pub artwork: Vec<ArtworkCandidate>,
    /// It is hardly the album that was asked for, whatever its id says. This shows the user why.
    pub doubt: Option<SearchResult>,
    /// What tells this edition from others: "CD, Album, Limited Edition + DVD".
    pub edition: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScrapedArtist {
    pub metadata: ArtistMetadata,
    pub artwork: Vec<ArtworkCandidate>,
    /// All it goes by, as far as the source knows them.
    pub names: Vec<String>,
}
