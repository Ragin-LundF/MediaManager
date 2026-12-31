//! `MusicBrainz`: artists and albums, with the tracks of every edition. No key. Covers come from the Cover Art Archive.
//!
//! It answers one request per second and is often busy, so nothing is asked twice.

mod answers;
mod convert;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::music::VARIOUS_ARTISTS;
use mm_domain::scraped::{ScrapedAlbum, ScrapedArtist, SearchResult};

use crate::error::ProviderError;
use crate::http::{Auth, HttpClient, HttpConfig, RateLimit};
use crate::matching::albums::base_title;
use crate::progress::{SearchStep, report};
use crate::provider::{MusicProvider, ScrapeLocale, SearchQuery};
use answers::{Artist, Artists, Group, Groups, Page, Release, Releases, Target};
use convert::{Album, Edition};

/// The core data is in the public domain (CC0); naming the source is a courtesy.
pub const MUSICBRAINZ_ATTRIBUTION: &str = "Music data provided by MusicBrainz, covers by the Cover Art Archive.";
pub const MUSICBRAINZ_URL: &str = "https://musicbrainz.org";

const API_URL: &str = "https://musicbrainz.org/ws/2";
/// One request per second is allowed; whoever asks more often gets no answer at all. The reserve covers their way
/// through the network.
const RATE: RateLimit = RateLimit { concurrent: 1, requests: 1, per: Duration::from_millis(1100) };
/// When it is busy without naming a pause.
const FIRST_BACKOFF: Duration = Duration::from_secs(1);
/// It has one limit for all its users together, for each second. At busy times that is used up after a quarter of the
/// second (measured 2026-12-30), and everybody is turned away until the next one. So many retries, each an eighth of a
/// second later within its second, meet the open quarter.
const RETRIES: u32 = 10;
/// Its entry for albums without an artist of their own.
const VARIOUS_ARTISTS_ID: &str = "89ad4ac3-39f7-470e-963a-56509c546377";

/// Albums of the same name whose tracks are looked at. With more of them the user has to pick.
const MOST_EXAMINED: usize = 3;
/// A page ends after 500 tracks. Famous albums have hundreds of editions.
const MOST_PAGES: usize = 3;
/// Search results with tracks that are kept, because the user or the job takes one of them next.
const MOST_KNOWN: usize = 60;

#[derive(Clone)]
pub struct MusicBrainz {
    http: Arc<HttpClient>,
    /// Oldest first.
    known: Arc<Mutex<VecDeque<Album>>>,
}

impl Default for MusicBrainz {
    fn default() -> Self {
        Self::with(API_URL, RATE, FIRST_BACKOFF)
    }
}

impl MusicBrainz {
    /// For tests: a server that may be asked as often as they like.
    #[must_use]
    pub fn at(url: &str) -> Self {
        let rate = RateLimit { concurrent: 1, requests: 1000, per: Duration::from_secs(1) };
        Self::with(url, rate, Duration::from_millis(1))
    }

    fn with(url: &str, rate: RateLimit, first_backoff: Duration) -> Self {
        let config = HttpConfig { base_url: url.to_owned(), auth: Auth::None, rate, first_backoff, limit_text: None };
        Self {
            http: Arc::new(HttpClient::new(config).with_staggered_retries(RETRIES, first_backoff / 8)),
            known: Arc::default(),
        }
    }

    async fn find(&self, query: &str) -> Result<Vec<Album>, ProviderError> {
        let parameters = [("fmt", "json"), ("limit", "25"), ("query", query)];
        let groups: Groups = self.http.get("/release-group", &parameters).await?;
        Ok(groups.release_groups.into_iter().map(Album::new).collect())
    }

    /// Reads the editions until one has the tracks of the search.
    async fn examine(&self, album: &mut Album, query: &SearchQuery) -> Result<(), ProviderError> {
        for _ in 0..MOST_PAGES {
            let offset = album.editions.len().to_string();
            let parameters = [
                ("fmt", "json"),
                ("release-group", album.id.as_str()),
                ("inc", "recordings labels url-rels"),
                ("limit", "100"),
                ("offset", &offset),
            ];
            let page: Releases = self.http.get("/release", &parameters).await?;
            let is_empty = page.releases.is_empty();
            album.editions.extend(page.releases.into_iter().map(Edition::new));
            album.has_all_editions = is_empty || album.editions.len() >= page.release_count;
            if album.has_all_editions || !album.fitting(query).is_empty() {
                break;
            }
        }
        Ok(())
    }

    fn known(&self, id: &str) -> Option<Album> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.iter().find(|album| album.id == id).cloned()
    }

    fn keep(&self, albums: Vec<Album>) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.retain(|old| albums.iter().all(|new| new.id != old.id));
        known.extend(albums);
        let surplus = known.len().saturating_sub(MOST_KNOWN);
        known.drain(..surplus);
    }

    async fn release(&self, id: &str, query: &SearchQuery) -> Result<(ScrapedAlbum, String), ProviderError> {
        let include = "aliases artist-credits labels recordings release-groups url-rels";
        let include = [("fmt", "json"), ("inc", include)];
        let mut release: Release = self.http.get(&format!("/release/{id}"), &include).await?;
        let mut album = Album::new(release.group.take().ok_or(ProviderError::InvalidAnswer)?);
        album.editions.push(Edition::new(release));
        Ok((album.scraped(query, album.editions.first()), album.id))
    }

    async fn group(&self, id: &str, query: &SearchQuery) -> Result<ScrapedAlbum, ProviderError> {
        let mut album = match self.known(id) {
            Some(album) => album,
            None => self.look_up(id).await?,
        };
        if !query.tracks.is_empty() && album.editions.is_empty() && !album.has_all_editions {
            self.examine(&mut album, query).await?;
        }
        let found = album.scraped(query, album.certain(query));
        self.keep(vec![album]);
        Ok(found)
    }

    /// The album that is linked to this one at Discogs: the same edition, or else at least the same album.
    async fn of_discogs(&self, ids: &[ExternalId], query: &SearchQuery) -> Result<ScrapedAlbum, ProviderError> {
        let mut error = ProviderError::UnsupportedId;
        for (provider, kind) in [(Provider::DiscogsRelease, "release"), (Provider::DiscogsMaster, "master")] {
            let Some(id) = id_of(ids, &provider)? else { continue };
            let page = format!("https://www.discogs.com/{kind}/{id}");
            let include = [("fmt", "json"), ("inc", "release-rels release-group-rels"), ("resource", page.as_str())];
            let found = match self.http.get::<Page>("/url", &include).await {
                Ok(found) => found,
                Err(ProviderError::NotFound) => {
                    error = ProviderError::NotFound;
                    continue;
                }
                Err(error) => return Err(error),
            };
            // With several of them nothing tells which one is meant.
            match &found.relations[..] {
                [Target { release: Some(release), .. }] => return Ok(self.release(&release.id, query).await?.0),
                [Target { release_group: Some(group), .. }] => return self.group(&group.id, query).await,
                _ => error = ProviderError::NotFound,
            }
        }
        Err(error)
    }

    async fn look_up(&self, id: &str) -> Result<Album, ProviderError> {
        let include = [("fmt", "json"), ("inc", "aliases artist-credits url-rels")];
        let group = self.http.get::<Group>(&format!("/release-group/{id}"), &include).await?;
        let mut album = Album::new(group);
        album.has_links = true;
        Ok(album)
    }
}

#[async_trait]
impl MusicProvider for MusicBrainz {
    fn provider(&self) -> Provider {
        Provider::MusicBrainz
    }

    async fn search_albums(&self, query: &SearchQuery) -> Result<Vec<SearchResult>, ProviderError> {
        let title = base_title(&query.title);
        if title.is_empty() {
            return Ok(Vec::new());
        }
        let is_by = match query.artist.as_deref() {
            Some(VARIOUS_ARTISTS) => format!(" AND arid:{VARIOUS_ARTISTS_ID}"),
            Some(artist) => format!(" AND artist:{}", phrase(artist)),
            None => String::new(),
        };
        let title = phrase(title);
        let mut albums = self.find(&format!("(releasegroup:{title} OR release:{title}){is_by}")).await?;
        if albums.is_empty() {
            // Nothing for the exact words: something close helps the user.
            let words = [Some(&query.title), query.artist.as_ref()].map(|text| text.map_or_default(|text| words(text)));
            let terms = [("releasegroup", &words[0]), ("artist", &words[1])];
            let terms = terms.iter().filter(|(_, words)| !words.is_empty());
            let terms: Vec<_> = terms.map(|(field, words)| format!("{field}:({words})")).collect();
            if !terms.is_empty() {
                albums = self.find(&terms.join(" AND ")).await?;
            }
        }
        let sorted = |albums: &[Album]| {
            let mut results: Vec<SearchResult> = albums.iter().map(|album| album.result(query)).collect();
            results.sort_by(|a, b| b.score.total_cmp(&a.score));
            results
        };
        if !query.tracks.is_empty() {
            let count = albums.len();
            // The comparison takes a second or more for each album.
            report(SearchStep::Results(sorted(&albums)));
            for album in albums.iter_mut().filter(|album| album.has_name(query)).take(MOST_EXAMINED) {
                report(SearchStep::Comparing(count));
                self.examine(album, query).await?;
            }
        }
        let results = sorted(&albums);
        self.keep(albums);
        Ok(results)
    }

    async fn search_artists(&self, query: &SearchQuery) -> Result<Vec<SearchResult>, ProviderError> {
        if query.title.trim().is_empty() {
            return Ok(Vec::new());
        }
        let name = phrase(&query.title);
        let search = format!("artist:{name} OR alias:{name} OR sortname:{name}");
        let parameters = [("fmt", "json"), ("limit", "10"), ("query", search.as_str())];
        let found: Artists = self.http.get("/artist", &parameters).await?;
        let mut results: Vec<SearchResult> =
            found.artists.into_iter().map(|artist| convert::artist_result(artist, query)).collect();
        results.sort_by(|a, b| b.score.total_cmp(&a.score));
        Ok(results)
    }

    async fn album(
        &self,
        ids: &[ExternalId],
        query: &SearchQuery,
        _locale: &ScrapeLocale,
    ) -> Result<ScrapedAlbum, ProviderError> {
        let release = id_of(ids, &Provider::MusicBrainzAlbum)?;
        let group = id_of(ids, &Provider::MusicBrainzReleaseGroup)?;
        if let Some(release) = release {
            match self.release(release, query).await {
                Ok((album, of)) if group.is_none_or(|group| group == of) => return Ok(album),
                // The two ids are of different albums, so nobody knows which one is right.
                Ok(_) => return Err(ProviderError::NotFound),
                Err(ProviderError::NotFound) => {}
                Err(error) => return Err(error),
            }
        }
        match group {
            Some(group) => self.group(group, query).await,
            None if release.is_some() => Err(ProviderError::NotFound),
            None => self.of_discogs(ids, query).await,
        }
    }

    async fn links(&self, ids: &[ExternalId]) -> Result<Vec<ExternalId>, ProviderError> {
        let id = id_of(ids, &Provider::MusicBrainzReleaseGroup)?.ok_or(ProviderError::UnsupportedId)?;
        let album = match self.known(id).filter(|album| album.has_links) {
            Some(album) => album,
            None => self.look_up(id).await?,
        };
        Ok(album.discogs.iter().map(|master| convert::id(Provider::DiscogsMaster, master)).collect())
    }

    async fn artist(&self, ids: &[ExternalId], _locale: &ScrapeLocale) -> Result<ScrapedArtist, ProviderError> {
        let id = id_of(ids, &Provider::MusicBrainzArtist)?.ok_or(ProviderError::UnsupportedId)?;
        let include = [("fmt", "json"), ("inc", "aliases url-rels")];
        Ok(convert::artist(self.http.get::<Artist>(&format!("/artist/{id}"), &include).await?))
    }
}

/// The id can come from a file, and it becomes part of the path.
pub(crate) fn id_of<'a>(ids: &'a [ExternalId], provider: &Provider) -> Result<Option<&'a str>, ProviderError> {
    let id = ids.iter().find(|id| id.provider == *provider).map(|id| id.value.trim());
    let is_valid = |id: &str| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    if id.is_some_and(|id| !is_valid(id)) { Err(ProviderError::UnsupportedId) } else { Ok(id) }
}

/// Exactly these words, whatever signs of the search language are among them.
fn phrase(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Words without any sign of the search language, in small letters as `AND` is one of its words too.
fn words(text: &str) -> String {
    let words = text.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ").to_lowercase()
}

#[cfg(test)]
mod tests;
