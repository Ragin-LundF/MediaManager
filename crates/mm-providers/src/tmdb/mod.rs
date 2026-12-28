//! The Movie Database, API version 3.

mod answers;
mod images;
mod movies;
mod people;
mod search;
mod sets;
mod shows;
mod texts;

pub use texts::certification;

use std::sync::Arc;
use std::time::Duration;

use mm_domain::metadata::{ExternalId, Provider};
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue};

use crate::error::ProviderError;
use crate::http::{Auth, HttpClient, HttpConfig, RateLimit};
use crate::provider::ScrapeLocale;

/// TMDB requires this text in the About dialog, together with its logo.
pub const TMDB_ATTRIBUTION: &str = "This product uses the TMDB API but is not endorsed or certified by TMDB.";
pub const TMDB_URL: &str = "https://www.themoviedb.org";

const API_URL: &str = "https://api.themoviedb.org/3";
/// TMDB asks to stay below about 40 requests per second.
const RATE: RateLimit = RateLimit { concurrent: 8, requests: 30, per: Duration::from_secs(1) };

#[derive(Clone)]
pub struct Tmdb {
    http: Arc<HttpClient>,
}

impl Tmdb {
    /// Takes both kinds of keys TMDB gives out: the short API key (v3) and the read access token (v4).
    ///
    /// # Errors
    /// `MissingKey` for a blank key, `RejectedKey` for one that cannot be sent. No request is made.
    pub fn new(key: &str) -> Result<Self, ProviderError> {
        Self::with_url(key, API_URL)
    }

    fn with_url(key: &str, base_url: &str) -> Result<Self, ProviderError> {
        let config = HttpConfig {
            base_url: base_url.to_owned(),
            auth: auth(key.trim())?,
            rate: RATE,
            first_backoff: Duration::from_secs(1),
            limit_text: None,
        };
        Ok(Self { http: Arc::new(HttpClient::new(config)) })
    }
}

fn auth(key: &str) -> Result<Auth, ProviderError> {
    if key.is_empty() {
        return Err(ProviderError::MissingKey);
    }
    // TMDB takes only tokens in the header. A v3 key is 32 hex digits, a token is much longer.
    if key.len() == 32 && key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(Auth::Query("api_key", key.to_owned()));
    }
    let mut value = HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| ProviderError::RejectedKey)?;
    value.set_sensitive(true);
    Ok(Auth::Headers(HeaderMap::from_iter([(AUTHORIZATION, value)])))
}

fn tmdb_id(id: u64) -> ExternalId {
    ExternalId { provider: Provider::Tmdb, value: id.to_string() }
}

/// The value of `include_image_language`: without it, only images in the request language are listed.
fn image_languages(locale: &ScrapeLocale) -> String {
    format!("{},{},null", locale.language, locale.fallback_language)
}

#[cfg(test)]
mod tests;
