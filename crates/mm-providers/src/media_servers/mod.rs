//! Media servers in the user's network: tells them which folders changed.

mod emby;
mod kodi;
mod plex;

use std::collections::HashSet;
use std::time::Duration;

use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::profile::MediaServer;
use mm_domain::servers::ServerUser;
use mm_domain::tv::EpisodeNumber;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{RequestBuilder, StatusCode, Url};
use serde::de::DeserializeOwned;
use unicode_normalization::UnicodeNormalization as _;

use crate::entry::{Entry, Play, Watched};
use crate::error::ProviderError;
use crate::http::{Auth, HttpClient, HttpConfig, RateLimit, parse};

const RATE: RateLimit = RateLimit { concurrent: 2, requests: 20, per: Duration::from_secs(1) };
/// With more changed folders, one look at the whole library is less work for the server.
const MOST_FOLDERS: usize = 50;
/// Items asked for at once.
const PAGE_SIZE: usize = 500;
/// A million items; ends a list whose end never comes.
const MOST_PAGES: usize = 2000;

/// A server that answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerInfo {
    pub name: String,
    /// The folders of its libraries, as it sees them; empty when it does not tell.
    pub folders: Vec<String>,
}

pub struct MediaServerClient {
    server: MediaServer,
    http: HttpClient,
    /// User name and password, for Kodi.
    login: Option<(String, String)>,
}

impl MediaServerClient {
    /// `secret` is an API key for Jellyfin and Emby, a token for Plex, and user name and password for Kodi, with a space
    /// between them. Only Kodi works without one.
    ///
    /// # Errors
    /// `InvalidAddress`, or `MissingKey`/`RejectedKey` for a secret that is none. No request is made.
    pub fn new(server: MediaServer, address: &str, secret: Option<&str>) -> Result<Self, ProviderError> {
        let base_url = server_address(address)?;
        let secret = secret.map(str::trim).filter(|secret| !secret.is_empty());
        let header = match (server, secret) {
            (MediaServer::Kodi, _) => None,
            (_, None) => return Err(ProviderError::MissingKey),
            (MediaServer::Jellyfin, Some(key)) => Some(("authorization", format!("MediaBrowser Token=\"{key}\""))),
            (MediaServer::Emby, Some(key)) => Some(("x-emby-token", key.to_owned())),
            (MediaServer::Plex, Some(key)) => Some(("x-plex-token", key.to_owned())),
        };
        let mut headers = HeaderMap::new();
        headers.insert(reqwest::header::ACCEPT, HeaderValue::from_static("application/json"));
        if let Some((name, value)) = header {
            let mut value = HeaderValue::from_str(&value).map_err(|_| ProviderError::RejectedKey)?;
            value.set_sensitive(true);
            headers.insert(HeaderName::from_static(name), value);
        }
        let http = HttpClient::new(HttpConfig {
            base_url,
            auth: Auth::Headers(headers),
            rate: RATE,
            first_backoff: Duration::from_secs(1),
            limit_text: None,
        });
        let login = secret.filter(|_| server == MediaServer::Kodi).map(|login| {
            let (user, password) = login.split_once(' ').unwrap_or((login, ""));
            (user.to_owned(), password.trim().to_owned())
        });
        Ok(Self { server, http, login })
    }

    /// Whether the server takes the secret, and what it has.
    ///
    /// # Errors
    /// It cannot be reached, or refuses.
    pub async fn check(&self) -> Result<ServerInfo, ProviderError> {
        match self.server {
            MediaServer::Jellyfin | MediaServer::Emby => emby::check(self).await,
            MediaServer::Plex => plex::check(self).await,
            MediaServer::Kodi => kodi::check(self).await,
        }
    }

    /// Tells the server to look at these folders again, as it sees them. Many of them become one look at everything. Each
    /// request is sent once.
    ///
    /// # Errors
    /// It cannot be reached, or refuses; it may know of some folders then. `UnknownFolders` when it has none of them.
    pub async fn refresh(&self, folders: &[String]) -> Result<(), ProviderError> {
        // macOS may take names of network drives apart (a + ¨); servers compare them with their own, whole ones.
        let folders: Vec<String> = folders.iter().map(|folder| folder.nfc().collect()).collect();
        let folders = (folders.len() <= MOST_FOLDERS).then_some(&folders[..]);
        match self.server {
            MediaServer::Jellyfin | MediaServer::Emby => emby::refresh(self, folders).await,
            MediaServer::Plex => plex::refresh(self, folders).await,
            MediaServer::Kodi => kodi::refresh(self, folders).await,
        }
    }

    /// What was watched. Only Kodi tells.
    ///
    /// # Errors
    /// It cannot be reached, refuses, or is no Kodi.
    pub async fn watched(&self) -> Result<Vec<Entry<Watched>>, ProviderError> {
        if self.server == MediaServer::Kodi { kodi::watched(self).await } else { Err(ProviderError::UnsupportedId) }
    }

    /// Who has an account at Jellyfin or Emby. The others do not tell.
    ///
    /// # Errors
    /// It cannot be reached, refuses, or is another server.
    pub async fn users(&self) -> Result<Vec<ServerUser>, ProviderError> {
        match self.server {
            MediaServer::Jellyfin | MediaServer::Emby => emby::users(self).await,
            MediaServer::Plex | MediaServer::Kodi => Err(ProviderError::UnsupportedId),
        }
    }

    /// Everything that `user` has watched, by the id from [`Self::users`]. At Plex it is the owner of the token. Only
    /// reads, page by page; dropping it ends that. For Kodi there is [`Self::watched`].
    ///
    /// # Errors
    /// It cannot be reached, refuses, or needs a user.
    pub async fn plays(&self, user: Option<&str>) -> Result<Vec<Play>, ProviderError> {
        match (self.server, user) {
            (MediaServer::Jellyfin | MediaServer::Emby, Some(user)) => emby::plays(self, user).await,
            (MediaServer::Plex, _) => plex::plays(self).await,
            _ => Err(ProviderError::UnsupportedId),
        }
    }

    async fn send(&self, path: &str, request: RequestBuilder) -> Result<Vec<u8>, ProviderError> {
        let (status, body) = self.http.once(path, request).await?;
        match status {
            status if status.is_success() => Ok(body),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(ProviderError::RejectedKey),
            StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST => Err(ProviderError::NotFound),
            _ => Err(ProviderError::Unavailable),
        }
    }

    async fn read<T: DeserializeOwned>(&self, path: &str, request: RequestBuilder) -> Result<T, ProviderError> {
        parse(path, &self.send(path, request).await?)
    }
}

/// A part of a list.
struct Page<T> {
    items: Vec<T>,
    /// Of the whole list, if the server tells.
    total: Option<usize>,
}

/// Asks for one page after the other, each by the place of its first item. The server decides how long they are. A list
/// that got shorter meanwhile is `InvalidAnswer`: what moved up was in none of the pages.
async fn all_pages<T>(ask: impl AsyncFn(usize) -> Result<Page<T>, ProviderError>) -> Result<Vec<T>, ProviderError> {
    let mut all = Vec::new();
    let mut expected = None;
    for _ in 0..MOST_PAGES {
        let Page { items, total } = ask(all.len()).await?;
        let is_last = items.is_empty();
        all.extend(items);
        expected = expected.max(total);
        if expected.is_some_and(|expected| all.len() >= expected) || (is_last && expected.is_none()) {
            return Ok(all);
        }
        if is_last {
            break;
        }
    }
    Err(ProviderError::InvalidAnswer)
}

/// Negative numbers are none.
fn episode_number(season: Option<i64>, episode: Option<i64>) -> Option<EpisodeNumber> {
    Some(EpisodeNumber { season: u32::try_from(season?).ok()?, episode: u32::try_from(episode?).ok()? })
}

/// The ids of services the app knows too.
fn known_ids(ids: impl IntoIterator<Item = (String, String)>) -> Vec<ExternalId> {
    let ids = ids.into_iter().map(|(provider, value)| ExternalId { provider: Provider::from(provider), value });
    ids.filter(|id| !matches!(id.provider, Provider::Other(_)) && !id.value.is_empty()).collect()
}

/// The address of a server as it is used and may be stored. Accepts `nas:8096` too.
///
/// # Errors
/// `InvalidAddress`, also when there is a password in it, which would end up in the settings.
pub fn server_address(address: &str) -> Result<String, ProviderError> {
    let address = address.trim();
    let address = if address.contains("://") { address.to_owned() } else { format!("http://{address}") };
    let url = Url::parse(&address).map_err(|_| ProviderError::InvalidAddress)?;
    let is_plain = url.username().is_empty() && url.password().is_none() && url.query().is_none();
    if !matches!(url.scheme(), "http" | "https") || !url.has_host() || !is_plain || url.fragment().is_some() {
        return Err(ProviderError::InvalidAddress);
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

/// Whether `folder` is `outer` or lies in it. Windows does not care about upper and lower case, nor about the slash.
#[must_use]
pub fn contains_folder(outer: &str, folder: &str) -> bool {
    let (outer, folder) = (comparable(outer), comparable(folder));
    folder.strip_prefix(&outer).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '\\']))
}

fn comparable(path: &str) -> String {
    let path: String = path.trim_end_matches(['/', '\\']).nfc().collect();
    let is_windows = path.contains('\\') || path.as_bytes().get(1) == Some(&b':');
    if is_windows { path.to_lowercase().replace('/', "\\") } else { path }
}

/// What a server has to look at in its own `locations`: changed folders inside them, and those of its locations that lie
/// in a changed folder.
fn to_look_at(locations: &[String], folders: &[String]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for folder in folders {
        if locations.iter().any(|location| contains_folder(location, folder)) {
            all.push(folder.clone());
        } else {
            all.extend(locations.iter().filter(|location| contains_folder(folder, location)).cloned());
        }
    }
    let mut seen = HashSet::new();
    all.retain(|folder| seen.insert(folder.clone()));
    all
}

#[cfg(test)]
mod tests;
