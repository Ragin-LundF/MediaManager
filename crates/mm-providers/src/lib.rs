//! Metadata and artwork providers: TMDB (movies, sets, TV; needs the user's key) and `TVmaze` (TV, no key).
//!
//! Dropping a future cancels its requests. Clones of a provider share one connection pool and one rate limit,
//! so create each provider once per key. All futures need a running tokio runtime.

mod error;
mod http;
mod matching;
mod provider;
mod text;
mod tmdb;
mod tvmaze;

#[cfg(test)]
mod test_support;

pub use error::ProviderError;
pub use matching::clear_match;
pub use provider::{ArtworkTarget, MovieProvider, MovieSetProvider, ScrapeLocale, SearchQuery, ShowProvider};
pub use tmdb::{TMDB_ATTRIBUTION, TMDB_URL, Tmdb};
pub use tvmaze::{TVMAZE_ATTRIBUTION, TVMAZE_LICENCE_URL, TVMAZE_URL, TvMaze};
