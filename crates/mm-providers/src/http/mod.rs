//! The HTTP client every provider uses: one host, limited rate, retries, bounded answers.

mod limiter;

use std::time::Duration;

use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue, RETRY_AFTER};
use reqwest::{Response, StatusCode, redirect};
use serde::de::DeserializeOwned;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc2822;
use tracing::debug;

use crate::error::ProviderError;
use limiter::Limiter;
pub use limiter::RateLimit;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Enough for daily soaps with thousands of episodes.
const MAX_ANSWER_BYTES: usize = 32 * 1024 * 1024;
const MAX_RETRIES: u32 = 3;
const MAX_REDIRECTS: usize = 3;

pub enum Auth {
    None,
    Bearer(HeaderValue),
    /// Sent as `api_key` in the URL, so no URL may get into an error or a log.
    QueryKey(String),
}

pub struct HttpConfig {
    /// Scheme and host, with a path prefix but without a slash at the end.
    pub base_url: String,
    pub auth: Auth,
    pub rate: RateLimit,
    /// Wait before the first retry; doubles with each further one.
    pub first_backoff: Duration,
}

pub struct HttpClient {
    http: reqwest::Client,
    base_url: String,
    query_key: Option<String>,
    limiter: Limiter,
    first_backoff: Duration,
}

/// A failed attempt.
enum Failure {
    Final(ProviderError),
    Retry { error: ProviderError, server_wants_pause: bool, retry_after: Option<Duration> },
}

impl HttpClient {
    /// # Panics
    /// When the TLS backend cannot be initialised, which is a broken build.
    pub fn new(config: HttpConfig) -> Self {
        let mut headers = HeaderMap::new();
        let mut query_key = None;
        match config.auth {
            Auth::None => {}
            Auth::Bearer(value) => {
                headers.insert(AUTHORIZATION, value);
            }
            Auth::QueryKey(key) => query_key = Some(key),
        }
        // The HTTP library logs redirect targets, which could repeat the key.
        let redirects = if query_key.is_some() { redirect::Policy::none() } else { same_origin_redirects() };
        let http = reqwest::Client::builder()
            .user_agent(concat!("MediaManager/", env!("CARGO_PKG_VERSION")))
            .default_headers(headers)
            .redirect(redirects)
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .expect("the TLS backend is compiled in");
        Self {
            http,
            base_url: config.base_url,
            query_key,
            limiter: Limiter::new(config.rate),
            first_backoff: config.first_backoff,
        }
    }

    /// Reads the JSON answer for `path`, which starts with a slash and holds no user data (it is logged).
    pub async fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<T, ProviderError> {
        let mut attempt = 0;
        loop {
            match self.attempt(path, query).await {
                Ok(body) => {
                    return serde_json::from_slice(&body).map_err(|error| {
                        debug!(path, line = error.line(), column = error.column(), "unexpected JSON");
                        ProviderError::InvalidAnswer
                    });
                }
                Err(Failure::Final(error)) => return Err(error),
                Err(Failure::Retry { error, .. }) if attempt == MAX_RETRIES => return Err(error),
                Err(Failure::Retry { server_wants_pause, retry_after, .. }) => {
                    let wait = retry_after.unwrap_or(self.first_backoff * 2_u32.pow(attempt));
                    if server_wants_pause {
                        self.limiter.pause(wait);
                    } else {
                        tokio::time::sleep(wait).await;
                    }
                }
            }
            attempt += 1;
        }
    }

    async fn attempt(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<u8>, Failure> {
        let _permit = self.limiter.acquire().await.map_err(Failure::Final)?;
        let mut request = self.http.get(format!("{}{path}", self.base_url)).query(query);
        if let Some(key) = &self.query_key {
            request = request.query(&[("api_key", key)]);
        }
        let response = request.send().await.map_err(|error| failed_request(path, &error))?;
        let status = response.status();
        debug!(path, status = status.as_u16(), "provider answered");
        if status.is_success() {
            return read_body(path, response).await;
        }
        Err(failed_status(status, retry_after(response.headers())))
    }
}

/// `TVmaze` answers a lookup with a redirect to the show.
fn same_origin_redirects() -> redirect::Policy {
    redirect::Policy::custom(|attempt| {
        let same_origin = attempt.previous().last().is_some_and(|from| from.origin() == attempt.url().origin());
        if same_origin && attempt.previous().len() <= MAX_REDIRECTS { attempt.follow() } else { attempt.stop() }
    })
}

async fn read_body(path: &str, mut response: Response) -> Result<Vec<u8>, Failure> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| failed_request(path, &error))? {
        if body.len() + chunk.len() > MAX_ANSWER_BYTES {
            debug!(path, "the answer is too large");
            return Err(Failure::Final(ProviderError::InvalidAnswer));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn failed_request(path: &str, error: &reqwest::Error) -> Failure {
    // Only facts, no error text: it contains the URL.
    debug!(path, connect = error.is_connect(), timeout = error.is_timeout(), "request failed");
    if error.is_connect() {
        return Failure::Final(ProviderError::Offline);
    }
    Failure::Retry { error: ProviderError::Unavailable, server_wants_pause: false, retry_after: None }
}

fn failed_status(status: StatusCode, retry_after: Option<Duration>) -> Failure {
    match status {
        StatusCode::UNAUTHORIZED => Failure::Final(ProviderError::RejectedKey),
        StatusCode::NOT_FOUND => Failure::Final(ProviderError::NotFound),
        StatusCode::TOO_MANY_REQUESTS => {
            Failure::Retry { error: ProviderError::RateLimited, server_wants_pause: true, retry_after }
        }
        status if status.is_server_error() => {
            Failure::Retry { error: ProviderError::Unavailable, server_wants_pause: retry_after.is_some(), retry_after }
        }
        _ => Failure::Final(ProviderError::Unavailable),
    }
}

/// The header holds seconds or a date.
fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?;
    if let Ok(seconds) = value.parse() {
        return Some(Duration::from_secs(seconds));
    }
    let date = OffsetDateTime::parse(value, &Rfc2822).ok()?;
    Some(Duration::try_from(date - OffsetDateTime::now_utc()).unwrap_or_default())
}

#[cfg(test)]
mod tests;
