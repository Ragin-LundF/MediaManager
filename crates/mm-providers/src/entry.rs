//! What a service knows about the user's movies and episodes.

use mm_domain::ids::Timestamp;
use mm_domain::metadata::ExternalId;
use mm_domain::tv::EpisodeNumber;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    Movie,
    Show,
    /// By its number in aired order.
    Episode(EpisodeNumber),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry<T> {
    /// Of the movie or show, never of the episode.
    pub ids: Vec<ExternalId>,
    pub kind: EntryKind,
    pub value: T,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Watched {
    pub plays: u32,
    pub last: Option<Timestamp>,
}

/// A movie or an episode that was watched, as a media server knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Play {
    /// Of the movie or show, for the user.
    pub title: String,
    /// Of the movie or show.
    pub ids: Vec<ExternalId>,
    /// `None` for a movie.
    pub episode: Option<PlayedEpisode>,
    pub watched: Watched,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayedEpisode {
    /// In the order of the server.
    pub number: Option<EpisodeNumber>,
    /// Its own; in a file with several episodes, those of the first.
    pub ids: Vec<ExternalId>,
    /// Number of the last episode in the file, if it holds several. Some in between may be missing.
    pub last: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rated {
    /// 1 to 10.
    pub rating: u8,
    pub at: Option<Timestamp>,
}
