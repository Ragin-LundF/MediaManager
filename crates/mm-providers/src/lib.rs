//! Metadata and artwork providers: TMDB (movies, sets, TV), TheTVDB (movies, TV), fanart.tv (images), OMDb (ratings) and Discogs (music)
//! with the user's own keys, and `TVmaze` (TV), `MusicBrainz` and `TheAudioDB` (music) without one.
//!
//! Also what the app tells other services: media servers in the network ([`MediaServerClient`]) and [`Trakt`]. Subtitles come from [`OpenSubtitles`].
//!
//! Dropping a future cancels its requests. Clones of a provider share one connection pool and one rate limit,
//! so create each provider once per key. All futures need a running tokio runtime.

mod discogs;
mod entry;
mod error;
mod fanart;
mod http;
mod matching;
mod media_servers;
mod musicbrainz;
mod omdb;
mod opensubtitles;
mod progress;
mod provider;
mod text;
mod theaudiodb;
mod tmdb;
mod trakt;
mod tvdb;
mod tvmaze;

#[cfg(test)]
mod test_server;
#[cfg(test)]
mod test_support;

pub use discogs::{DISCOGS_ATTRIBUTION, DISCOGS_TOKEN_URL, DISCOGS_URL, Discogs};
pub use entry::{Entry, EntryKind, Play, PlayedEpisode, Rated, Watched};
pub use error::ProviderError;
pub use fanart::{FANART_TV_ATTRIBUTION, FANART_TV_URL, FanartTv};
pub use matching::albums::{base_title, clear_album, is_same_artist};
pub use matching::clear_match;
pub use media_servers::{MediaServerClient, ServerInfo, contains_folder, server_address};
pub use musicbrainz::{MUSICBRAINZ_ATTRIBUTION, MUSICBRAINZ_URL, MusicBrainz};
pub use omdb::{OMDB_ATTRIBUTION, OMDB_URL, Omdb};
pub use opensubtitles::{
    OPENSUBTITLES_ATTRIBUTION, OPENSUBTITLES_KEY_URL, OPENSUBTITLES_URL, OpenSubtitles, SubtitleHit, SubtitleQuery,
    SubtitleQuota,
};
pub use progress::{SearchListener, SearchStep, listen, report};
pub use provider::{
    ArtworkProvider, ArtworkTarget, MovieProvider, MovieSetProvider, MusicProvider, Numbering, QueryTrack,
    RatingProvider, ScrapeLocale, SearchQuery, ShowProvider,
};
pub use text::is_generic_name;
pub use theaudiodb::{THEAUDIODB_ATTRIBUTION, THEAUDIODB_URL, TheAudioDb};
pub use tmdb::{TMDB_ATTRIBUTION, TMDB_URL, Tmdb};
pub use trakt::{DeviceCode, Login, TRAKT_APPS_URL, Tokens, Trakt};
pub use tvdb::{TVDB_ATTRIBUTION, TVDB_URL, Tvdb};
pub use tvmaze::{TVMAZE_ATTRIBUTION, TVMAZE_LICENCE_URL, TVMAZE_URL, TvMaze};
