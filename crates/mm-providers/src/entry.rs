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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rated {
    /// 1 to 10.
    pub rating: u8,
    pub at: Option<Timestamp>,
}
