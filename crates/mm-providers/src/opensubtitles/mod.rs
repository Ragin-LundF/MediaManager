//! OpenSubtitles.com: finds and loads subtitles, with the user's own API key and account.

mod answers;

use std::cmp::Reverse;
use std::sync::Arc;
use std::time::Duration;

use mm_domain::languages::{REGIONAL, is_wanted_language, to_subtitle_language};
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::tv::EpisodeNumber;
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT};
use serde::de::DeserializeOwned;
use serde_json::json;
use tokio::sync::Mutex;

use crate::error::ProviderError;
use crate::http::{Auth, HttpClient, HttpConfig, Method, RateLimit, StatusCode, parse};
use answers::{Found, Link, List, Session, User};

pub const OPENSUBTITLES_ATTRIBUTION: &str = "Subtitles provided by OpenSubtitles.com.";
pub const OPENSUBTITLES_URL: &str = "https://www.opensubtitles.com";
pub const OPENSUBTITLES_KEY_URL: &str = "https://www.opensubtitles.com/consumers";

/// The token only ever goes to this host. The one that the login names for VIPs is left out.
const API_URL: &str = "https://api.opensubtitles.com/api/v1";
/// It allows 40 requests in 10 seconds.
const RATE: RateLimit = RateLimit { concurrent: 2, requests: 3, per: Duration::from_secs(1) };

/// What is known of a video.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubtitleQuery {
    /// Made of the size, the start and the end of the file.
    pub hash: Option<String>,
    /// Of the movie or the show.
    pub ids: Vec<ExternalId>,
    pub title: String,
    pub year: Option<u16>,
    /// Then the ids are those of the show, also when the number is not known.
    pub is_episode: bool,
    /// As it was aired.
    pub episode: Option<EpisodeNumber>,
    /// Codes as in the names of subtitles. One without a region stands for all of its regions.
    pub languages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each stands for itself")]
pub struct SubtitleHit {
    pub file: u64,
    /// Two letters, with the region where it matters: `pt-BR`.
    pub language: String,
    /// The release it was made for.
    pub release: String,
    pub is_forced: bool,
    /// For people who hear badly.
    pub is_sdh: bool,
    /// Made for exactly this file.
    pub fits_file: bool,
    pub is_machine_made: bool,
    pub is_trusted: bool,
    pub downloads: u64,
}

/// What an account may still load today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubtitleQuota {
    pub left: u32,
    pub per_day: u32,
}

#[derive(Clone)]
pub struct OpenSubtitles {
    http: Arc<HttpClient>,
    account: Option<Arc<(String, String)>>,
    /// Valid for a day.
    token: Arc<Mutex<Option<String>>>,
}

impl OpenSubtitles {
    /// `secrets` is the API key, followed by a space, the user name, a space and the password. The key alone can only
    /// search.
    ///
    /// # Errors
    /// `MissingKey` for a blank key. No request is made.
    pub fn new(secrets: &str) -> Result<Self, ProviderError> {
        Self::at(secrets, API_URL)
    }

    /// Like [`Self::new`] on another server, for tests.
    ///
    /// # Errors
    /// The same.
    pub fn at(secrets: &str, base_url: &str) -> Result<Self, ProviderError> {
        let mut parts = secrets.trim().splitn(3, ' ');
        let key = parts.next().filter(|key| !key.is_empty()).ok_or(ProviderError::MissingKey)?;
        let mut key = HeaderValue::from_str(key).map_err(|_| ProviderError::RejectedKey)?;
        key.set_sensitive(true);
        let mut headers = HeaderMap::from_iter([(reqwest::header::HeaderName::from_static("api-key"), key)]);
        // It turns away apps that do not name themselves like this.
        headers.insert(USER_AGENT, HeaderValue::from_static(concat!("MediaManager v", env!("CARGO_PKG_VERSION"))));
        let config = HttpConfig {
            base_url: base_url.to_owned(),
            auth: Auth::Headers(headers),
            rate: RATE,
            first_backoff: Duration::from_secs(1),
            limit_text: None,
        };
        let account = parts.next().zip(parts.next()).map(|(user, password)| (user.to_owned(), password.to_owned()));
        Ok(Self { http: Arc::new(HttpClient::new(config)), account: account.map(Arc::new), token: Arc::default() })
    }

    /// Subtitles for a video, the best ones first: by the content of the file and the ids, else by the title.
    ///
    /// # Errors
    /// The server gives no answer, or does not take the key.
    pub async fn search(&self, query: &SubtitleQuery) -> Result<Vec<SubtitleHit>, ProviderError> {
        let mut hits = Vec::new();
        let ids = query.id_parameters();
        if query.hash.is_some() || !ids.is_empty() {
            hits = self.list(query, ids).await?;
        }
        if hits.is_empty() && !query.title.trim().is_empty() {
            let mut title = vec![("query", query.title.trim().to_lowercase())];
            title.extend(query.year.filter(|_| !query.is_episode).map(|year| ("year", year.to_string())));
            hits = self.list(query, title).await?;
        }
        let rank = |hit: &SubtitleHit| {
            let place = query.languages.iter().position(|language| is_wanted_language(language, &hit.language));
            // Nobody can ask for forced ones, and one of them is no subtitle for the whole film.
            let quality = (hit.is_machine_made, Reverse(hit.is_trusted), Reverse(hit.downloads));
            (hit.is_forced, Reverse(hit.fits_file), place, quality)
        };
        hits.sort_by_key(rank);
        Ok(hits)
    }

    async fn list(
        &self,
        query: &SubtitleQuery,
        mut parameters: Vec<(&str, String)>,
    ) -> Result<Vec<SubtitleHit>, ProviderError> {
        parameters.extend(query.hash.iter().map(|hash| ("moviehash", hash.clone())));
        if let Some(number) = query.episode {
            parameters
                .extend([("season_number", number.season.to_string()), ("episode_number", number.episode.to_string())]);
        }
        let mut languages: Vec<String> = query.languages.iter().flat_map(|language| names_of(language)).collect();
        languages.sort_unstable();
        languages.dedup();
        if !languages.is_empty() {
            parameters.push(("languages", languages.join(",")));
        }
        // In another order, or with capitals, it answers with a redirect.
        parameters.sort();
        let list: List =
            self.send("/subtitles", || self.http.request(Method::GET, "/subtitles").query(&parameters)).await?;
        Ok(list.data.into_iter().filter_map(|found| convert(found.attributes)).collect())
    }

    /// The link to a subtitle as `SubRip`, and how many downloads are left if the server says so. It counts as one of
    /// today's downloads.
    ///
    /// # Errors
    /// `QuotaUsed` when none is left, `MissingKey` without an account.
    pub async fn link(&self, file: u64) -> Result<(String, Option<u32>), ProviderError> {
        let body = json!({ "file_id": file, "sub_format": "srt" });
        let link: Link = self
            .with_token("/download", |token| {
                self.http.request(Method::POST, "/download").bearer_auth(token).json(&body)
            })
            .await?;
        Ok((link.link, link.remaining))
    }

    /// Also tells whether the key and the account work.
    ///
    /// # Errors
    /// `MissingKey` without an account.
    pub async fn quota(&self) -> Result<SubtitleQuota, ProviderError> {
        let ask = |token: &str| self.http.request(Method::GET, "/infos/user").bearer_auth(token);
        let user: User = self.with_token("/infos/user", ask).await?;
        Ok(SubtitleQuota { left: user.data.remaining_downloads, per_day: user.data.allowed_downloads })
    }

    async fn with_token<T: DeserializeOwned>(
        &self,
        path: &str,
        request: impl Fn(&str) -> reqwest::RequestBuilder,
    ) -> Result<T, ProviderError> {
        let token = self.token(None).await?;
        match self.send(path, || request(&token)).await {
            Err(ProviderError::RejectedKey) => {
                let token = self.token(Some(&token)).await?;
                self.send(path, || request(&token)).await
            }
            answer => answer,
        }
    }

    /// Logs in when there is no token yet, or only the `expired` one. A refused login is not tried again: too many of
    /// them lock the account.
    async fn token(&self, expired: Option<&str>) -> Result<String, ProviderError> {
        let account = self.account.as_ref().ok_or(ProviderError::MissingKey)?;
        let mut token = self.token.lock().await;
        if let Some(known) = token.as_ref().filter(|known| Some(known.as_str()) != expired) {
            return Ok(known.clone());
        }
        let body = json!({ "username": account.0, "password": account.1 });
        let login = || self.http.request(Method::POST, "/login").json(&body);
        let session: Session = self.send("/login", login).await.map_err(|error| match error {
            // It answers a name it cannot read with status 400.
            ProviderError::NotFound => ProviderError::RejectedKey,
            error => error,
        })?;
        Ok(token.insert(session.token).clone())
    }

    /// Not repeated when the server fails: a download may have been counted.
    async fn send<T: DeserializeOwned>(
        &self,
        path: &str,
        request: impl FnOnce() -> reqwest::RequestBuilder,
    ) -> Result<T, ProviderError> {
        let (status, body) = self.http.once(path, request()).await?;
        match status {
            status if status.is_success() => parse(path, &body),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(ProviderError::RejectedKey),
            StatusCode::NOT_ACCEPTABLE => Err(ProviderError::QuotaUsed),
            StatusCode::TOO_MANY_REQUESTS => Err(ProviderError::RateLimited),
            StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST => Err(ProviderError::NotFound),
            _ => Err(ProviderError::Unavailable),
        }
    }
}

impl SubtitleQuery {
    /// Of one source: the server wants all of them to fit.
    fn id_parameters(&self) -> Vec<(&'static str, String)> {
        let of = |provider: Provider, movie, show| {
            let id = self.ids.iter().find(|id| id.provider == provider)?;
            let digits = id.value.trim().trim_start_matches("tt").trim_start_matches('0');
            let is_number = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
            is_number.then(|| (if self.is_episode { show } else { movie }, digits.to_owned()))
        };
        let imdb = of(Provider::Imdb, "imdb_id", "parent_imdb_id");
        imdb.or_else(|| of(Provider::Tmdb, "tmdb_id", "parent_tmdb_id")).into_iter().collect()
    }
}

/// It knows some languages only with a region.
fn names_of(language: &str) -> Vec<String> {
    let regional = REGIONAL.iter().filter(|known| is_wanted_language(language, known));
    let names: Vec<String> = regional.map(|known| known.to_lowercase()).collect();
    if names.is_empty() { vec![language.to_owned()] } else { names }
}

fn convert(found: Found) -> Option<SubtitleHit> {
    // Halves for a movie in two files do not fit any other one.
    let [file] = found.files.as_slice() else { return None };
    let language = found.language.filter(|code| code.split('-').next().is_some_and(|code| code.len() == 2))?;
    Some(SubtitleHit {
        file: file.file_id,
        language: to_subtitle_language(&language),
        release: found.release.filter(|name| !name.trim().is_empty()).or(file.file_name.clone()).unwrap_or_default(),
        is_forced: found.foreign_parts_only,
        is_sdh: found.hearing_impaired,
        fits_file: found.moviehash_match,
        is_machine_made: found.ai_translated || found.machine_translated,
        is_trusted: found.from_trusted,
        downloads: found.download_count,
    })
}

#[cfg(test)]
mod tests;
