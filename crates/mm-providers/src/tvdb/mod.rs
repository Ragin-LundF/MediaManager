//! `TheTVDB`, API version 4: shows and movies. It has no ratings.

mod answers;
mod convert;
mod movies;
mod shows;

use std::sync::Arc;
use std::time::Duration;

use mm_domain::languages::to_three_letters;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::scraped::SearchResult;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::Mutex;

use crate::error::ProviderError;
use crate::http::{Auth, HttpClient, HttpConfig, RateLimit};
use crate::matching::{self, Candidate};
use crate::provider::{ScrapeLocale, SearchQuery};
use answers::{Answer, Hit, Remote, Token};

/// `TheTVDB` asks for this text with a direct link.
pub const TVDB_ATTRIBUTION: &str =
    "Metadata provided by TheTVDB. Please consider adding missing information or subscribing.";
pub const TVDB_URL: &str = "https://thetvdb.com";

const API_URL: &str = "https://api4.thetvdb.com/v4";
/// `TheTVDB` names no numbers.
const RATE: RateLimit = RateLimit { concurrent: 6, requests: 20, per: Duration::from_secs(1) };

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Movie,
    Show,
}

#[derive(Clone)]
pub struct Tvdb {
    http: Arc<HttpClient>,
    login: Arc<Login>,
    /// Valid for a month.
    token: Arc<Mutex<Option<String>>>,
}

#[derive(Serialize)]
struct Login {
    apikey: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pin: Option<String>,
}

impl Tvdb {
    /// `key` is the API key, followed by a space and the PIN of the subscriber if the key needs one.
    ///
    /// # Errors
    /// `MissingKey` for a blank key. No request is made.
    pub fn new(key: &str) -> Result<Self, ProviderError> {
        Self::with_url(key, API_URL)
    }

    fn with_url(key: &str, base_url: &str) -> Result<Self, ProviderError> {
        let mut parts = key.split_whitespace().map(str::to_owned);
        let login = Login { apikey: parts.next().ok_or(ProviderError::MissingKey)?, pin: parts.next() };
        let config = HttpConfig {
            base_url: base_url.to_owned(),
            auth: Auth::None,
            rate: RATE,
            first_backoff: Duration::from_secs(1),
            limit_text: None,
        };
        Ok(Self { http: Arc::new(HttpClient::new(config)), login: Arc::new(login), token: Arc::default() })
    }

    async fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<Answer<T>, ProviderError> {
        let token = self.token(None).await?;
        match self.http.get_with(&token, path, query).await {
            Err(ProviderError::RejectedKey) => {
                let token = self.token(Some(&token)).await?;
                self.http.get_with(&token, path, query).await
            }
            answer => answer,
        }
    }

    /// Logs in when there is no token yet, or only the `expired` one.
    async fn token(&self, expired: Option<&str>) -> Result<String, ProviderError> {
        let mut token = self.token.lock().await;
        if let Some(known) = token.as_ref().filter(|known| Some(known.as_str()) != expired) {
            return Ok(known.clone());
        }
        let answer = self.http.post("/login", &*self.login).await;
        let answer: Answer<Token> = answer.map_err(|error| match error {
            // It answers a key it cannot read with status 400.
            ProviderError::NotFound => ProviderError::RejectedKey,
            error => error,
        })?;
        Ok(token.insert(answer.data.token).clone())
    }

    async fn search(
        &self,
        kind: Kind,
        query: &SearchQuery,
        locale: &ScrapeLocale,
    ) -> Result<Vec<SearchResult>, ProviderError> {
        if query.title.trim().is_empty() {
            return Ok(Vec::new());
        }
        let kind = if kind == Kind::Movie { "movie" } else { "series" };
        let hits: Answer<Vec<Hit>> =
            self.get("/search", &[("query", &query.title), ("type", kind), ("limit", "20")]).await?;
        let mut candidates: Vec<Candidate> = hits.data.into_iter().map(|hit| convert::candidate(hit, locale)).collect();
        for candidate in &mut candidates {
            candidate.rate(query);
        }
        matching::sort(&mut candidates);
        Ok(candidates.into_iter().map(|candidate| candidate.result).collect())
    }

    async fn resolve(&self, kind: Kind, id: &ExternalId) -> Result<u64, ProviderError> {
        let value = id.value.trim();
        match id.provider {
            Provider::Tvdb => value.parse().map_err(|_| ProviderError::UnsupportedId),
            // The id can come from a file, and it becomes part of the path.
            Provider::Imdb if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_alphanumeric()) => {
                let found: Answer<Vec<Remote>> = self.get(&format!("/search/remoteid/{value}"), &[]).await?;
                let mut found = found.data.into_iter();
                let found = found.find_map(|found| if kind == Kind::Movie { found.movie } else { found.series });
                found.map(|found| found.id).ok_or(ProviderError::NotFound)
            }
            _ => Err(ProviderError::UnsupportedId),
        }
    }
}

fn tvdb_id(id: u64) -> ExternalId {
    ExternalId { provider: Provider::Tvdb, value: id.to_string() }
}

/// The codes `TheTVDB` has for the wanted languages, the best one first.
fn languages(locale: &ScrapeLocale) -> Vec<String> {
    let mut languages = vec![to_three_letters(&locale.language), to_three_letters(&locale.fallback_language)];
    languages.dedup();
    languages
}

#[cfg(test)]
mod tests;
