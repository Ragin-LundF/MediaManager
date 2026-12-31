//! Discogs: labels, genres, styles and profiles, and a second search. Only with the token of the user.
//!
//! It takes over nothing but what Discogs also gives away as CC0 data, so no images: those are only shown while the user
//! chooses.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::music::{AlbumMetadata, ArtistMetadata};
use mm_domain::scraped::{MusicFacts, ScrapedAlbum, ScrapedArtist, SearchResult};
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue};
use serde::Deserialize;

use crate::error::ProviderError;
use crate::http::{Auth, HttpClient, HttpConfig, RateLimit};
use crate::matching::albums::{base_title, rate, title_reason};
use crate::matching::similarity;
use crate::musicbrainz::id_of;
use crate::provider::{MusicProvider, ScrapeLocale, SearchQuery};
use crate::text::filled;

/// What its API documentation asks for.
pub const DISCOGS_ATTRIBUTION: &str = "This application uses Discogs' API but is not affiliated with, sponsored or endorsed by Discogs. 'Discogs' is a trademark of Zink Media, LLC.";
pub const DISCOGS_URL: &str = "https://www.discogs.com";
/// Where users get their tokens.
pub const DISCOGS_TOKEN_URL: &str = "https://www.discogs.com/settings/developers";

const API_URL: &str = "https://api.discogs.com";
const RATE: RateLimit = RateLimit { concurrent: 2, requests: 60, per: Duration::from_mins(1) };

#[derive(Deserialize)]
struct Page {
    results: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    id: u64,
    /// "Artist - Title" of an album.
    title: String,
    year: Option<String>,
    country: Option<String>,
    thumb: Option<String>,
}

/// A release, or a master: what all editions of an album have in common, without labels.
#[derive(Deserialize)]
struct Release {
    id: u64,
    title: String,
    /// 0 stands for nothing.
    year: Option<u16>,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    styles: Vec<String>,
    #[serde(default)]
    labels: Vec<Named>,
    /// Only of a release that has one.
    master_id: Option<u64>,
    /// Only of a release: what is in the box.
    #[serde(default)]
    formats: Vec<Format>,
}

#[derive(Deserialize)]
struct Format {
    name: String,
    /// How many, as text.
    qty: Option<String>,
    #[serde(default)]
    descriptions: Vec<String>,
    /// "Digipak".
    text: Option<String>,
}

impl Format {
    /// "2× CD, Album, Limited Edition".
    fn text(self) -> String {
        let name = match self.qty.as_deref() {
            Some(count) if !matches!(count, "" | "0" | "1") => format!("{count}× {}", self.name),
            _ => self.name,
        };
        std::iter::once(name).chain(self.descriptions).chain(filled(self.text)).collect::<Vec<_>>().join(", ")
    }
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct Artist {
    id: u64,
    name: String,
    /// In English, with links in brackets.
    profile: Option<String>,
}

impl Release {
    fn album(self, provider: Provider) -> ScrapedAlbum {
        let master = self.master_id.filter(|id| *id > 0).map(|master| id(Provider::DiscogsMaster, master));
        let mut labels: Vec<String> = Vec::new();
        for label in self.labels.into_iter().map(|label| without_number(&label.name).to_owned()) {
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
        let metadata = AlbumMetadata {
            title: self.title,
            year: self.year.filter(|year| *year > 0),
            genres: self.genres,
            styles: self.styles,
            labels,
            ids: std::iter::once(id(provider, self.id)).chain(master).collect(),
            ..AlbumMetadata::default()
        };
        let formats: Vec<String> = self.formats.into_iter().map(Format::text).collect();
        ScrapedAlbum { metadata, edition: filled(Some(formats.join(" + "))), ..ScrapedAlbum::default() }
    }
}

impl Hit {
    fn album(self, provider: Provider, query: &SearchQuery) -> SearchResult {
        let (artist, title) = match self.title.split_once(" - ") {
            Some((artist, title)) => (filled(Some(without_number(artist).to_owned())), title.to_owned()),
            None => (None, self.title),
        };
        let year = self.year.and_then(|year| year.parse().ok());
        let music = MusicFacts { artist: artist.clone(), country: filled(self.country), ..MusicFacts::default() };
        let mut result = result(id(provider, self.id), title, self.thumb, music);
        result.year = year;
        rate(&mut result, query, &Vec::from_iter(artist), &Vec::from_iter(year), Vec::new());
        result
    }

    fn artist(self, query: &SearchQuery) -> SearchResult {
        let name = without_number(&self.title).to_owned();
        // The number is all that tells two artists of one name apart.
        let note = (name != self.title).then(|| self.title.clone());
        let music = MusicFacts { note, ..MusicFacts::default() };
        let mut result = result(id(Provider::DiscogsArtist, self.id), name, self.thumb, music);
        result.score = similarity(&query.title, &result.title);
        result.reasons = vec![title_reason(result.score)];
        result
    }
}

fn result(id: ExternalId, title: String, picture: Option<String>, music: MusicFacts) -> SearchResult {
    SearchResult {
        id,
        title,
        original_title: None,
        year: None,
        overview: None,
        poster_url: filled(picture),
        score: 0.0,
        reasons: Vec::new(),
        music: Some(music),
    }
}

fn id(provider: Provider, value: u64) -> ExternalId {
    ExternalId { provider, value: value.to_string() }
}

/// "Foxes" for "Foxes (2)", the second artist or label of this name.
fn without_number(name: &str) -> &str {
    let name = name.trim();
    let base = name.strip_suffix(')').and_then(|name| name.rsplit_once(" ("));
    match base {
        Some((base, number)) if !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()) => base,
        _ => name,
    }
}

/// Without its signs for links and letters: `[a=Foxes (2)]`, `[url=…]text[/url]`, `[b]`. A link that has only a number
/// goes, as nobody can read it.
fn plain_profile(profile: &str) -> String {
    let mut parts = profile.split('[');
    let mut text = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let Some((sign, after)) = part.split_once(']') else {
            text.push('[');
            text.push_str(part);
            continue;
        };
        let kind = sign.trim_start_matches('/');
        let is_number = |digits: &str| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
        match sign.split_once('=') {
            Some(("a" | "l" | "r" | "m", name)) if !is_number(name) => text.push_str(without_number(name)),
            Some(("a" | "l" | "r" | "m" | "url", _)) => {}
            None if matches!(kind, "b" | "i" | "u" | "s" | "url") => {}
            None if sign.starts_with(['a', 'l', 'r', 'm']) && is_number(&sign[1..]) => {}
            _ => {
                text.push('[');
                text.push_str(sign);
                text.push(']');
            }
        }
        text.push_str(after);
    }
    text.replace('\r', "").trim().to_owned()
}

#[derive(Clone)]
pub struct Discogs {
    http: Arc<HttpClient>,
}

impl Discogs {
    /// # Errors
    /// `MissingKey` for a blank token, `RejectedKey` for one that cannot be sent. No request is made.
    pub fn new(token: &str) -> Result<Self, ProviderError> {
        Self::at(token, API_URL)
    }

    /// For tests: another server.
    ///
    /// # Errors
    /// Like [`Self::new`].
    pub fn at(token: &str, url: &str) -> Result<Self, ProviderError> {
        if token.trim().is_empty() {
            return Err(ProviderError::MissingKey);
        }
        let header = HeaderValue::from_str(&format!("Discogs token={}", token.trim()));
        let mut header = header.map_err(|_| ProviderError::RejectedKey)?;
        header.set_sensitive(true);
        let config = HttpConfig {
            base_url: url.to_owned(),
            auth: Auth::Headers(HeaderMap::from_iter([(AUTHORIZATION, header)])),
            rate: RATE,
            first_backoff: Duration::from_secs(5),
            limit_text: None,
        };
        Ok(Self { http: Arc::new(HttpClient::new(config)) })
    }

    async fn find(&self, kind: &str, query: &[(&str, &str)]) -> Result<Vec<Hit>, ProviderError> {
        let query = [&[("type", kind), ("per_page", "10")], query].concat();
        Ok(self.http.get::<Page>("/database/search", &query).await?.results)
    }
}

#[async_trait]
impl MusicProvider for Discogs {
    fn provider(&self) -> Provider {
        Provider::Discogs
    }

    async fn search_albums(&self, query: &SearchQuery) -> Result<Vec<SearchResult>, ProviderError> {
        let mut words = vec![("release_title", base_title(&query.title))];
        words.extend(query.artist.as_deref().map(|artist| ("artist", artist)));
        // An album with a single edition has no master.
        for (kind, provider) in [("master", Provider::DiscogsMaster), ("release", Provider::DiscogsRelease)] {
            let found = self.find(kind, &words).await?;
            if !found.is_empty() {
                return Ok(sorted(found.into_iter().map(|hit| hit.album(provider.clone(), query)).collect()));
            }
        }
        Ok(Vec::new())
    }

    async fn search_artists(&self, query: &SearchQuery) -> Result<Vec<SearchResult>, ProviderError> {
        let found = self.find("artist", &[("q", &query.title)]).await?;
        Ok(sorted(found.into_iter().map(|hit| hit.artist(query)).collect()))
    }

    async fn album(
        &self,
        ids: &[ExternalId],
        _query: &SearchQuery,
        _locale: &ScrapeLocale,
    ) -> Result<ScrapedAlbum, ProviderError> {
        for (provider, path) in [(Provider::DiscogsRelease, "releases"), (Provider::DiscogsMaster, "masters")] {
            if let Some(id) = id_of(ids, &provider)? {
                return Ok(self.http.get::<Release>(&format!("/{path}/{id}"), &[]).await?.album(provider));
            }
        }
        Err(ProviderError::UnsupportedId)
    }

    async fn artist(&self, ids: &[ExternalId], locale: &ScrapeLocale) -> Result<ScrapedArtist, ProviderError> {
        let known = id_of(ids, &Provider::DiscogsArtist)?.ok_or(ProviderError::UnsupportedId)?;
        let artist: Artist = self.http.get(&format!("/artists/{known}"), &[]).await?;
        let is_wanted = [&locale.language, &locale.fallback_language].into_iter().any(|language| language == "en");
        let metadata = ArtistMetadata {
            name: without_number(&artist.name).to_owned(),
            biography: filled(artist.profile.filter(|_| is_wanted).map(|profile| plain_profile(&profile))),
            ids: vec![id(Provider::DiscogsArtist, artist.id)],
            ..ArtistMetadata::default()
        };
        Ok(ScrapedArtist { metadata, ..ScrapedArtist::default() })
    }
}

fn sorted(mut results: Vec<SearchResult>) -> Vec<SearchResult> {
    results.sort_by(|first, second| second.score.total_cmp(&first.score));
    results
}

#[cfg(test)]
mod tests;
