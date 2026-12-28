//! OMDb: the ratings of `IMDb`, Rotten Tomatoes and Metacritic.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use mm_domain::metadata::{Provider, Rating};
use serde::Deserialize;

use crate::error::ProviderError;
use crate::http::{Auth, HttpClient, HttpConfig, RateLimit};
use crate::provider::RatingProvider;

/// OMDb's content is under CC BY-NC 4.0, which asks for the source.
pub const OMDB_ATTRIBUTION: &str =
    "Ratings provided by OMDb, licensed under CC BY-NC 4.0. OMDb is not endorsed by or affiliated with IMDb.com.";
pub const OMDB_URL: &str = "https://www.omdbapi.com";

/// OMDb names no limit but the one per day.
const RATE: RateLimit = RateLimit { concurrent: 4, requests: 10, per: Duration::from_secs(1) };
/// A free key has 1,000 requests a day.
const LIMIT_TEXT: &str = "limit";

/// "N/A" stands for nothing.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Answer {
    error: Option<String>,
    #[serde(default)]
    ratings: Vec<SourceRating>,
    #[serde(rename = "imdbVotes")]
    imdb_votes: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SourceRating {
    source: String,
    /// "8.3/10", "76/100" or "88%".
    value: String,
}

#[derive(Clone)]
pub struct Omdb {
    http: Arc<HttpClient>,
}

impl Omdb {
    /// # Errors
    /// `MissingKey` for a blank key. No request is made.
    pub fn new(key: &str) -> Result<Self, ProviderError> {
        Self::with_url(key, OMDB_URL)
    }

    fn with_url(key: &str, base_url: &str) -> Result<Self, ProviderError> {
        if key.trim().is_empty() {
            return Err(ProviderError::MissingKey);
        }
        let config = HttpConfig {
            base_url: base_url.to_owned(),
            auth: Auth::Query("apikey", key.trim().to_owned()),
            rate: RATE,
            first_backoff: Duration::from_secs(1),
            limit_text: Some(LIMIT_TEXT),
        };
        Ok(Self { http: Arc::new(HttpClient::new(config)) })
    }
}

#[async_trait]
impl RatingProvider for Omdb {
    async fn ratings(&self, imdb: &str) -> Result<Vec<Rating>, ProviderError> {
        let answer: Answer = self.http.get("/", &[("i", imdb.trim())]).await?;
        match answer.error {
            Some(error) if error.contains(LIMIT_TEXT) => return Err(ProviderError::RateLimited),
            Some(error) if error.contains("API key") => return Err(ProviderError::RejectedKey),
            Some(_) => return Err(ProviderError::NotFound),
            None => {}
        }
        let votes = answer.imdb_votes.and_then(|votes| votes.replace(',', "").parse().ok()).unwrap_or(0);
        Ok(answer.ratings.iter().filter_map(|rating| convert(rating, votes)).collect())
    }
}

fn convert(rating: &SourceRating, imdb_votes: u32) -> Option<Rating> {
    let (provider, votes) = match rating.source.as_str() {
        "Internet Movie Database" => (Provider::Imdb, imdb_votes),
        "Rotten Tomatoes" => (Provider::RottenTomatoes, 0),
        "Metacritic" => (Provider::Metacritic, 0),
        _ => return None,
    };
    let (value, max) = match rating.value.split_once('/') {
        Some((value, max)) => (value, max.parse().ok()?),
        None => (rating.value.strip_suffix('%')?, 100.0),
    };
    Some(Rating { provider, value: value.parse().ok()?, max, votes })
}

#[cfg(test)]
mod tests;
