//! The HTTP client every provider uses: one host, limited rate, retries, bounded answers.

mod limiter;

use std::time::Duration;

pub use reqwest::Method;
pub use reqwest::StatusCode;
use reqwest::header::{HeaderMap, RETRY_AFTER};
use reqwest::{RequestBuilder, Response, redirect};
use serde::Serialize;
use serde::de::DeserializeOwned;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc2822;
use tracing::debug;

use crate::error::ProviderError;
use crate::progress::{SearchStep, report};
use limiter::Limiter;
pub use limiter::RateLimit;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Enough for daily soaps with thousands of episodes.
const MAX_ANSWER_BYTES: usize = 32 * 1024 * 1024;
const MAX_RETRIES: u32 = 3;
/// The pause before a retry does not double more often than that.
const MAX_DOUBLINGS: u32 = 3;
const MAX_REDIRECTS: usize = 3;

pub enum Auth {
    None,
    Headers(HeaderMap),
    /// A parameter with this name in the URL, so no URL may get into an error or a log.
    Query(&'static str, String),
    /// Part of `base_url`, for which the same is true.
    Address,
}

pub struct HttpConfig {
    /// Scheme and host, with a path prefix but without a slash at the end.
    pub base_url: String,
    pub auth: Auth,
    pub rate: RateLimit,
    /// Wait before the first retry; doubles with each further one.
    pub first_backoff: Duration,
    /// What the text of a 401 contains when not the key is wrong, but the user asked too often today.
    pub limit_text: Option<&'static str>,
}

pub struct HttpClient {
    http: reqwest::Client,
    base_url: String,
    query_key: Option<(&'static str, String)>,
    limiter: Limiter,
    first_backoff: Duration,
    limit_text: Option<&'static str>,
    retries: u32,
    stagger: Option<Duration>,
}

/// A failed attempt.
enum Failure {
    Final(ProviderError),
    Retry { error: ProviderError, server_wants_pause: bool, retry_after: Option<Duration> },
}

struct Answer {
    body: Vec<u8>,
    has_pages: bool,
}

impl Failure {
    fn error(self) -> ProviderError {
        match self {
            Self::Final(error) | Self::Retry { error, .. } => error,
        }
    }
}

impl HttpClient {
    /// # Panics
    /// When the TLS backend cannot be initialised, which is a broken build.
    pub fn new(config: HttpConfig) -> Self {
        let mut headers = HeaderMap::new();
        let mut query_key = None;
        let is_in_url = matches!(config.auth, Auth::Query(..) | Auth::Address);
        match config.auth {
            Auth::None | Auth::Address => {}
            Auth::Headers(keys) => headers = keys,
            Auth::Query(name, key) => query_key = Some((name, key)),
        }
        // The HTTP library logs redirect targets, which could repeat the key.
        let redirects = if is_in_url { redirect::Policy::none() } else { same_origin_redirects() };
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
            limit_text: config.limit_text,
            retries: MAX_RETRIES,
            stagger: None,
        }
    }

    /// For a host whose limit for all users together is used up early in each second: when it names a pause, that is
    /// believed. `stagger` comes on top, so that the retries do not all fall on the same moment of a second.
    pub fn with_staggered_retries(self, retries: u32, stagger: Duration) -> Self {
        Self { retries, stagger: Some(stagger), ..self }
    }

    /// Reads the JSON answer for `path`, which starts with a slash and holds no user data (it is logged).
    pub async fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<T, ProviderError> {
        self.send(path, || self.http.get(self.url(path)).query(query)).await
    }

    /// Like [`Self::get`], with a token that is only known by now.
    pub async fn get_with<T: DeserializeOwned>(
        &self,
        token: &str,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, ProviderError> {
        self.send(path, || self.http.get(self.url(path)).query(query).bearer_auth(token)).await
    }

    pub async fn post<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Result<T, ProviderError> {
        self.send(path, || self.http.post(self.url(path)).json(body)).await
    }

    /// One page of a list, and whether the server has the list in pages at all.
    pub async fn get_page<T: DeserializeOwned>(
        &self,
        token: &str,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<(T, bool), ProviderError> {
        let answer = self.answer(path, || self.http.get(self.url(path)).query(query).bearer_auth(token)).await?;
        Ok((parse(path, &answer.body)?, answer.has_pages))
    }

    /// For [`Self::once`]. `path` as for [`Self::get`].
    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http.request(method, self.url(path))
    }

    /// Sends a request that must not be repeated, because the server may have done its work although no answer came.
    /// Every answer counts, whatever its status, except that a server without time is asked once more.
    pub async fn once(&self, path: &str, request: RequestBuilder) -> Result<(StatusCode, Vec<u8>), ProviderError> {
        let again = request.try_clone();
        let (status, wait, body) = self.exchange(path, request).await?;
        let (Some(again), StatusCode::TOO_MANY_REQUESTS) = (again, status) else { return Ok((status, body)) };
        self.limiter.pause(wait.unwrap_or(self.first_backoff));
        let (status, _, body) = self.exchange(path, again).await?;
        Ok((status, body))
    }

    /// Like [`Self::once`], but a server without time is not asked again.
    pub async fn exchange(
        &self,
        path: &str,
        request: RequestBuilder,
    ) -> Result<(StatusCode, Option<Duration>, Vec<u8>), ProviderError> {
        let _permit = self.limiter.acquire().await?;
        let response = request.send().await.map_err(|error| failed_request(path, &error).error())?;
        let (status, wait) = (response.status(), retry_after(response.headers()));
        debug!(path, status = status.as_u16(), "server answered");
        Ok((status, wait, read_body(path, response).await.map_err(Failure::error)?))
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }

    async fn send<T: DeserializeOwned>(
        &self,
        path: &str,
        request: impl Fn() -> RequestBuilder,
    ) -> Result<T, ProviderError> {
        parse(path, &self.answer(path, request).await?.body)
    }

    async fn answer(&self, path: &str, request: impl Fn() -> RequestBuilder) -> Result<Answer, ProviderError> {
        let mut attempt = 0;
        loop {
            match self.attempt(path, request()).await {
                Ok(answer) => {
                    if attempt > 0 {
                        report(SearchStep::Resumed);
                    }
                    return Ok(answer);
                }
                Err(Failure::Final(error)) => return Err(error),
                // A broken server is not asked as often as a busy one.
                Err(Failure::Retry { error, server_wants_pause, .. })
                    if attempt >= if server_wants_pause { self.retries } else { MAX_RETRIES } =>
                {
                    return Err(error);
                }
                Err(Failure::Retry { server_wants_pause, retry_after, .. }) => {
                    // An overloaded server often names a second, whoever asks and however often.
                    let growing =
                        retry_after.unwrap_or_default().max(self.first_backoff * 2_u32.pow(attempt.min(MAX_DOUBLINGS)));
                    let named = self.stagger.and_then(|stagger| Some(retry_after? + stagger));
                    let wait = named.unwrap_or(growing);
                    if server_wants_pause {
                        report(SearchStep::Pausing);
                        self.limiter.pause(wait);
                    } else {
                        tokio::time::sleep(wait).await;
                    }
                }
            }
            attempt += 1;
        }
    }

    async fn attempt(&self, path: &str, mut request: RequestBuilder) -> Result<Answer, Failure> {
        let _permit = self.limiter.acquire().await.map_err(Failure::Final)?;
        if let Some(key) = &self.query_key {
            request = request.query(&[key]);
        }
        let response = request.send().await.map_err(|error| failed_request(path, &error))?;
        let status = response.status();
        debug!(path, status = status.as_u16(), "provider answered");
        if status.is_success() {
            let has_pages = response.headers().contains_key("x-pagination-page");
            return Ok(Answer { has_pages, body: read_body(path, response).await? });
        }
        if let Some(text) = self.limit_text.filter(|_| status == StatusCode::UNAUTHORIZED) {
            let body = read_body(path, response).await?;
            let is_limit = String::from_utf8_lossy(&body).contains(text);
            let error = if is_limit { ProviderError::RateLimited } else { ProviderError::RejectedKey };
            return Err(Failure::Final(error));
        }
        Err(failed_status(status, retry_after(response.headers())))
    }
}

pub fn parse<T: DeserializeOwned>(path: &str, body: &[u8]) -> Result<T, ProviderError> {
    serde_json::from_slice(body).map_err(|error| {
        debug!(path, line = error.line(), column = error.column(), "unexpected JSON");
        ProviderError::InvalidAnswer
    })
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
        StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST => Failure::Final(ProviderError::NotFound),
        StatusCode::TOO_MANY_REQUESTS => {
            Failure::Retry { error: ProviderError::RateLimited, server_wants_pause: true, retry_after }
        }
        status if status.is_server_error() => {
            // A busy server is busy for every request.
            let is_busy = status == StatusCode::SERVICE_UNAVAILABLE;
            let error = if is_busy { ProviderError::Busy } else { ProviderError::Unavailable };
            Failure::Retry { error, server_wants_pause: is_busy || retry_after.is_some(), retry_after }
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
