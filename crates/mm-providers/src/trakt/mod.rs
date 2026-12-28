//! Trakt: watched state, ratings and collection of the user, through an app the user made there. This client can read and
//! add; it knows no request that removes anything.

mod answers;
mod send;

use std::fmt;
use std::time::Duration;

use mm_domain::ids::Timestamp;
use mm_domain::metadata::ExternalId;
use mm_domain::tv::EpisodeNumber;
use reqwest::header::{HeaderMap, HeaderValue};
use reqwest::{RequestBuilder, StatusCode, Url};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;

use crate::entry::{Entry, EntryKind, Rated, Watched};
use crate::error::ProviderError;
use crate::http::{Auth, HttpClient, HttpConfig, Method, RateLimit, parse};
use answers::{Code, Collected, RatedItem, Token, WatchedMovie, WatchedShow};
use send::{CHUNK, body};

/// Where users make their app.
pub const TRAKT_APPS_URL: &str = "https://app.trakt.tv/settings/apps";

const API_URL: &str = "https://api.trakt.tv";
const LOGIN_URL: &str = "https://auth.trakt.tv";
/// One change per second is allowed. Reading may be faster, but there is little to read.
const RATE: RateLimit = RateLimit { concurrent: 1, requests: 1, per: Duration::from_millis(1100) };
const PAGE_SIZE: &str = "250";
/// Far more than anybody has watched; ends a list whose end never comes.
const MOST_PAGES: u32 = 2000;

pub struct Trakt {
    api: HttpClient,
    login: HttpClient,
    app: AppKey,
}

/// The app of the user.
struct AppKey {
    id: String,
    /// Trakt does not want it from desktop apps any more; only older apps may need it.
    secret: Option<String>,
}

/// What the user confirms in the browser.
#[derive(Clone)]
pub struct DeviceCode {
    /// To be typed in at `url`.
    pub user_code: String,
    pub url: String,
    /// Between two questions whether the user has confirmed.
    pub interval: Duration,
    pub valid_for: Duration,
    device: String,
}

/// The answer to the question whether the user has confirmed.
pub enum Login {
    Waiting,
    /// Like waiting, but the questions come too fast.
    SlowDown,
    Done(Tokens),
    /// Refused, or too late: a new code is needed.
    Ended,
}

/// Lets the app act for the user. Never shown, not even in a log.
#[derive(Clone, PartialEq, Eq)]
pub struct Tokens {
    pub access: String,
    /// Works only once.
    pub refresh: String,
    pub expires: Timestamp,
}

impl fmt::Debug for Tokens {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Tokens").field("expires", &self.expires).finish_non_exhaustive()
    }
}

impl fmt::Debug for DeviceCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("DeviceCode").finish_non_exhaustive()
    }
}

impl Trakt {
    /// `app` is the client id of the user's app at Trakt, followed by a space and its secret if it needs one.
    ///
    /// # Errors
    /// `MissingKey` for a blank text, `RejectedKey` for one that cannot be a client id. No request is made.
    pub fn new(app: &str) -> Result<Self, ProviderError> {
        Self::at(app, API_URL, LOGIN_URL)
    }

    /// [`Self::new`] with other addresses, for tests.
    ///
    /// # Errors
    /// The same.
    pub fn at(app: &str, api_url: &str, login_url: &str) -> Result<Self, ProviderError> {
        let mut parts = app.split_whitespace().map(str::to_owned);
        let app = AppKey { id: parts.next().ok_or(ProviderError::MissingKey)?, secret: parts.next() };
        let mut id = HeaderValue::from_str(&app.id).map_err(|_| ProviderError::RejectedKey)?;
        id.set_sensitive(true);
        let client = |url: &str, headers| {
            HttpClient::new(HttpConfig {
                base_url: url.to_owned(),
                auth: Auth::Headers(headers),
                rate: RATE,
                first_backoff: Duration::from_secs(2),
                limit_text: None,
            })
        };
        let headers = HeaderMap::from_iter(
            [("trakt-api-key", id), ("trakt-api-version", HeaderValue::from_static("2"))]
                .map(|(name, value)| (reqwest::header::HeaderName::from_static(name), value)),
        );
        Ok(Self { api: client(api_url, headers), login: client(login_url, HeaderMap::new()), app })
    }

    /// Starts a login: the user has to confirm the code in the browser.
    ///
    /// # Errors
    /// `RejectedKey` when Trakt does not know the client id.
    pub async fn device_code(&self) -> Result<DeviceCode, ProviderError> {
        let (status, body) = self.post("/oauth/device/code", json!({})).await?;
        if status.is_client_error() {
            return Err(ProviderError::RejectedKey);
        }
        let code: Code = read("/oauth/device/code", status, &body)?;
        // The app opens it, so it must be what it claims to be.
        let url = Url::parse(&code.verification_url).map_err(|_| ProviderError::InvalidAnswer)?;
        let is_trakt = url.host_str().is_some_and(|host| host == "trakt.tv" || host.ends_with(".trakt.tv"));
        if url.scheme() != "https" || !is_trakt {
            return Err(ProviderError::InvalidAnswer);
        }
        Ok(DeviceCode {
            user_code: code.user,
            url: url.into(),
            interval: Duration::from_secs(code.interval.max(1)),
            valid_for: Duration::from_secs(code.expires_in),
            device: code.device,
        })
    }

    /// Asks once whether the user has confirmed.
    ///
    /// # Errors
    /// There is no answer that says so.
    pub async fn login(&self, code: &DeviceCode) -> Result<Login, ProviderError> {
        const PATH: &str = "/oauth/device/token";
        // Asked again anyway, so not at once after a refusal for asking too often.
        let request = self.form(PATH, json!({ "code": code.device }));
        let (status, _, body) = self.login.exchange(PATH, request).await?;
        Ok(match status.as_u16() {
            400 => Login::Waiting,
            429 => Login::SlowDown,
            404 | 409 | 410 | 418 => Login::Ended,
            _ => Login::Done(tokens(read(PATH, status, &body)?)),
        })
    }

    /// Gets new tokens. The old ones do not work any more then, so the new ones must be stored at once.
    ///
    /// # Errors
    /// `RejectedKey` when the user has to log in again.
    pub async fn refresh(&self, refresh_token: &str) -> Result<Tokens, ProviderError> {
        const PATH: &str = "/oauth/token";
        let fields = json!({ "refresh_token": refresh_token, "grant_type": "refresh_token" });
        let (status, body) = self.post(PATH, fields).await?;
        if matches!(status, StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED) {
            return Err(ProviderError::RejectedKey);
        }
        Ok(tokens(read(PATH, status, &body)?))
    }

    /// Makes a token worthless.
    ///
    /// # Errors
    /// There is no answer that says so.
    pub async fn revoke(&self, access_token: &str) -> Result<(), ProviderError> {
        let (status, _) = self.post("/oauth/revoke", json!({ "token": access_token })).await?;
        check(status)
    }

    /// All movies and episodes that were watched.
    ///
    /// # Errors
    /// `RejectedKey` for a token that does not work any more.
    pub async fn watched(&self, token: &str) -> Result<Vec<Entry<Watched>>, ProviderError> {
        let movies: Vec<WatchedMovie> = self.list(token, "/sync/watched/movies", &[]).await?;
        // Specials would be left out otherwise, and then look as if nobody had watched them.
        let query = [("extended", "progress"), ("specials", "true")];
        let shows: Vec<WatchedShow> = self.list(token, "/sync/watched/shows", &query).await?;
        let movies = movies.into_iter().map(WatchedMovie::entry);
        Ok(movies.chain(shows.into_iter().flat_map(WatchedShow::entries)).collect())
    }

    /// The user's ratings of movies, shows and episodes.
    ///
    /// # Errors
    /// Like [`Self::watched`].
    pub async fn ratings(&self, token: &str) -> Result<Vec<Entry<Rated>>, ProviderError> {
        let mut entries = Vec::new();
        for path in ["/sync/ratings/movies", "/sync/ratings/shows", "/sync/ratings/episodes"] {
            let items: Vec<RatedItem> = self.list(token, path, &[]).await?;
            entries.extend(items.into_iter().filter_map(RatedItem::entry));
        }
        Ok(entries)
    }

    /// The movies and episodes the user owns, as Trakt knows it.
    ///
    /// # Errors
    /// Like [`Self::watched`].
    pub async fn collection(&self, token: &str) -> Result<Vec<Entry<()>>, ProviderError> {
        let movies: Vec<Collected> = self.list(token, "/sync/collection/movies", &[]).await?;
        let shows: Vec<Collected> = self.list(token, "/sync/collection/shows", &[]).await?;
        Ok(movies.into_iter().chain(shows).flat_map(Collected::entries).collect())
    }

    /// Adds a play to each, and gives how many Trakt did not know. At most [`Self::MOST_AT_ONCE`]. Trakt does not notice
    /// a play it has already, so nothing is sent twice.
    ///
    /// # Errors
    /// `RejectedKey` as for [`Self::watched`]. After any other error the plays may be there or not.
    pub async fn add_plays(&self, token: &str, plays: &[Entry<Watched>]) -> Result<usize, ProviderError> {
        let fields = |watched: &Watched| json!({ "watched_at": time_text(watched.last) });
        self.add(token, "/sync/history", body(plays, fields)).await
    }

    /// Sets ratings, like [`Self::add_plays`].
    ///
    /// # Errors
    /// The same.
    pub async fn add_ratings(&self, token: &str, ratings: &[Entry<Rated>]) -> Result<usize, ProviderError> {
        let fields = |rated: &Rated| match rated.at {
            Some(at) => json!({ "rating": rated.rating, "rated_at": time_text(Some(at)) }),
            None => json!({ "rating": rated.rating }),
        };
        self.add(token, "/sync/ratings", body(ratings, fields)).await
    }

    /// Adds to the collection, like [`Self::add_plays`]; the value is since when the user has it.
    ///
    /// # Errors
    /// The same, and `AccountLimit`.
    pub async fn add_to_collection(&self, token: &str, owned: &[Entry<Timestamp>]) -> Result<usize, ProviderError> {
        let fields = |added: &Timestamp| json!({ "collected_at": time_text(Some(*added)) });
        self.add(token, "/sync/collection", body(owned, fields)).await
    }

    /// Whether Trakt can find a title by one of these ids; those of an episode are the ids of its show.
    #[must_use]
    pub fn can_find(ids: &[ExternalId], kind: EntryKind) -> bool {
        send::can_find(ids, kind)
    }

    pub const MOST_AT_ONCE: usize = CHUNK;

    /// Whether Trakt knows the client id.
    ///
    /// # Errors
    /// `RejectedKey` or `Refused` if not.
    pub async fn check(&self) -> Result<(), ProviderError> {
        const PATH: &str = "/movies/trending";
        let (status, _) = self.api.once(PATH, self.api.request(Method::GET, PATH).query(&[("limit", "1")])).await?;
        check(status)
    }

    async fn list<T: DeserializeOwned>(
        &self,
        token: &str,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<Vec<T>, ProviderError> {
        let mut all = Vec::new();
        for page in 1..=MOST_PAGES {
            let page = page.to_string();
            let mut query = query.to_vec();
            query.extend([("page", page.as_str()), ("limit", PAGE_SIZE)]);
            // Pages can be shorter than asked for, and the number of pages is not always right: an empty one is the end.
            let (items, has_pages) = self.api.get_page::<Vec<T>>(token, path, &query).await?;
            let is_last = items.is_empty() || !has_pages;
            all.extend(items);
            if is_last {
                return Ok(all);
            }
        }
        Err(ProviderError::InvalidAnswer)
    }

    async fn add(&self, token: &str, path: &str, body: Value) -> Result<usize, ProviderError> {
        let request = self.api.request(Method::POST, path).bearer_auth(token).json(&body);
        let (status, answer) = self.api.once(path, request).await?;
        let answer: Value = read(path, status, &answer)?;
        Ok(send::count_unknown(&answer["not_found"]))
    }

    async fn post(&self, path: &str, fields: Value) -> Result<(StatusCode, Vec<u8>), ProviderError> {
        self.login.once(path, self.form(path, fields)).await
    }

    fn form(&self, path: &str, fields: Value) -> RequestBuilder {
        let mut body = Map::from_iter([("client_id".to_owned(), json!(self.app.id))]);
        if let Some(secret) = &self.app.secret {
            body.insert("client_secret".to_owned(), json!(secret));
        }
        if let Value::Object(fields) = fields {
            body.extend(fields);
        }
        self.login.request(Method::POST, path).json(&body)
    }
}

fn read<T: DeserializeOwned>(path: &str, status: StatusCode, body: &[u8]) -> Result<T, ProviderError> {
    check(status)?;
    parse(path, body)
}

fn check(status: StatusCode) -> Result<(), ProviderError> {
    match status.as_u16() {
        200..=299 => Ok(()),
        401 => Err(ProviderError::RejectedKey),
        403 => Err(ProviderError::Refused),
        420 => Err(ProviderError::AccountLimit),
        429 => Err(ProviderError::RateLimited),
        500.. => Err(ProviderError::Unavailable),
        _ => Err(ProviderError::InvalidAnswer),
    }
}

fn tokens(token: Token) -> Tokens {
    let expires = Timestamp(OffsetDateTime::now_utc().unix_timestamp().saturating_add(token.expires_in));
    Tokens { access: token.access, refresh: token.refresh, expires }
}

/// Trakt accepts "unknown" for a time nobody knows.
fn time_text(time: Option<Timestamp>) -> String {
    let time = time.and_then(|time| OffsetDateTime::from_unix_timestamp(time.0).ok());
    let text = time.and_then(|time| time.format(&time::format_description::well_known::Rfc3339).ok());
    text.unwrap_or_else(|| "unknown".to_owned())
}

#[cfg(test)]
mod tests;
