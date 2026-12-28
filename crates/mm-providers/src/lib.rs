//! Metadata and artwork providers: TMDB (movies, sets, TV), TheTVDB (movies, TV), fanart.tv (images) and OMDb (ratings)
//! with the user's own keys, and `TVmaze` (TV) without a key.
//!
//! Also what the app tells other services: media servers in the network ([`MediaServerClient`]) and [`Trakt`]. Subtitles come from [`OpenSubtitles`].
//!
//! Dropping a future cancels its requests. Clones of a provider share one connection pool and one rate limit,
//! so create each provider once per key. All futures need a running tokio runtime.

mod entry;
mod error;
mod fanart;
mod http;
mod matching;
mod media_servers;
mod omdb;
mod opensubtitles;
mod provider;
mod text;
mod tmdb;
mod trakt;
mod tvdb;
mod tvmaze;

#[cfg(test)]
mod test_server;
#[cfg(test)]
mod test_support;

pub use entry::{Entry, EntryKind, Rated, Watched};
pub use error::ProviderError;
pub use fanart::{FANART_TV_ATTRIBUTION, FANART_TV_URL, FanartTv};
pub use matching::clear_match;
pub use media_servers::{MediaServerClient, ServerInfo, contains_folder, server_address};
pub use omdb::{OMDB_ATTRIBUTION, OMDB_URL, Omdb};
pub use opensubtitles::{
    OPENSUBTITLES_ATTRIBUTION, OPENSUBTITLES_KEY_URL, OPENSUBTITLES_URL, OpenSubtitles, SubtitleHit, SubtitleQuery,
    SubtitleQuota,
};
pub use provider::{
    ArtworkProvider, ArtworkTarget, MovieProvider, MovieSetProvider, Numbering, RatingProvider, ScrapeLocale,
    SearchQuery, ShowProvider,
};
pub use text::is_generic_name;
pub use tmdb::{TMDB_ATTRIBUTION, TMDB_URL, Tmdb};
pub use trakt::{DeviceCode, Login, TRAKT_APPS_URL, Tokens, Trakt};
pub use tvdb::{TVDB_ATTRIBUTION, TVDB_URL, Tvdb};
pub use tvmaze::{TVMAZE_ATTRIBUTION, TVMAZE_LICENCE_URL, TVMAZE_URL, TvMaze};
