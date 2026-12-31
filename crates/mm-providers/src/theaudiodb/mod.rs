//! `TheAudioDB`: genres, styles, texts, ratings and images of albums and artists.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::metadata::{ExternalId, Provider, Rating};
use mm_domain::music::{AlbumMetadata, ArtistMetadata};
use mm_domain::scraped::{MusicFacts, ScrapedAlbum, ScrapedArtist, SearchResult};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::error::ProviderError;
use crate::http::{Auth, HttpClient, HttpConfig, RateLimit};
use crate::matching::albums::{base_title, rate, title_reason};
use crate::matching::similarity;
use crate::musicbrainz::id_of;
use crate::provider::{MusicProvider, ScrapeLocale, SearchQuery};
use crate::text::filled;

/// Its terms ask to name it as the source.
pub const THEAUDIODB_ATTRIBUTION: &str = "Music data and artwork provided by TheAudioDB.";
pub const THEAUDIODB_URL: &str = "https://www.theaudiodb.com";

const API_URL: &str = "https://www.theaudiodb.com/api/v1/json";
/// Its documentation gives this one to everybody. Its terms ask for a paid key before an app goes into an app store.
const FREE_KEY: &str = "123";
/// Requests per minute with the free key, and with one of supporters.
const FREE_REQUESTS: usize = 30;
const OWN_REQUESTS: usize = 100;

const ALBUM_IMAGES: [(&str, ArtworkKind); 2] =
    [("strAlbumThumb", ArtworkKind::Poster), ("strAlbumCDart", ArtworkKind::Disc)];
const ARTIST_IMAGES: [(&str, ArtworkKind); 9] = [
    ("strArtistThumb", ArtworkKind::Poster),
    ("strArtistFanart", ArtworkKind::Fanart),
    ("strArtistFanart2", ArtworkKind::Fanart),
    ("strArtistFanart3", ArtworkKind::Fanart),
    ("strArtistFanart4", ArtworkKind::Fanart),
    ("strArtistLogo", ArtworkKind::Clearlogo),
    ("strArtistBanner", ArtworkKind::Banner),
    ("strArtistClearart", ArtworkKind::Clearart),
    ("strArtistWideThumb", ArtworkKind::Landscape),
];

/// An album or artist. All values are texts, also the numbers, and "0" stands for nothing.
#[derive(Deserialize)]
struct Entry(Map<String, Value>);

/// `null` when nothing was found.
#[derive(Deserialize)]
struct Answer {
    #[serde(alias = "album", alias = "artists")]
    found: Option<Vec<Entry>>,
}

impl Entry {
    fn text(&self, name: &str) -> Option<String> {
        filled(self.0.get(name)?.as_str().map(ToOwned::to_owned)).filter(|text| text != "0")
    }

    fn list(&self, name: &str) -> Vec<String> {
        self.text(name).into_iter().collect()
    }

    fn number(&self, name: &str) -> Option<u16> {
        self.text(name)?.parse().ok()
    }

    /// In the wanted language, or in the one to fall back to. The English text has no language in its name.
    fn translated(&self, name: &str, locale: &ScrapeLocale) -> Option<String> {
        [&locale.language, &locale.fallback_language].into_iter().find_map(|language| match language.as_str() {
            "en" => self.text(name),
            "sv" => self.text(&format!("{name}SE")),
            "ja" => self.text(&format!("{name}JP")),
            "zh" => self.text(&format!("{name}CN")),
            other => self.text(&format!("{name}{}", other.to_uppercase())),
        })
    }

    /// Without a preview: there are smaller copies, but nothing says that every image has them.
    fn images(&self, kinds: &[(&str, ArtworkKind)]) -> Vec<ArtworkCandidate> {
        let image = |(name, kind): &(&str, ArtworkKind)| {
            Some(ArtworkCandidate {
                kind: *kind,
                provider: Provider::TheAudioDb,
                url: self.text(name)?,
                preview_url: None,
                width: None,
                height: None,
                language: None,
                votes: 0,
            })
        };
        kinds.iter().filter_map(image).collect()
    }

    fn ids(&self, names: &[(&str, Provider)]) -> Vec<ExternalId> {
        let id = |(name, provider): &(&str, Provider)| {
            Some(ExternalId { provider: provider.clone(), value: self.text(name)? })
        };
        names.iter().filter_map(id).collect()
    }

    fn album(&self, locale: &ScrapeLocale) -> ScrapedAlbum {
        let rating = self.text("intScore").and_then(|score| score.parse().ok()).map(|value| Rating {
            provider: Provider::TheAudioDb,
            value,
            max: 10.0,
            votes: self.text("intScoreVotes").and_then(|votes| votes.parse().ok()).unwrap_or(0),
        });
        let metadata = AlbumMetadata {
            title: self.text("strAlbum").unwrap_or_default(),
            year: self.number("intYearReleased"),
            genres: self.list("strGenre"),
            styles: self.list("strStyle"),
            labels: self.list("strLabel"),
            review: self.translated("strDescription", locale),
            ratings: rating.into_iter().collect(),
            ids: self.ids(&[
                ("idAlbum", Provider::AudioDbAlbum),
                ("strMusicBrainzID", Provider::MusicBrainzReleaseGroup),
                ("idArtist", Provider::AudioDbArtist),
                ("strDiscogsID", Provider::DiscogsMaster),
            ]),
            ..AlbumMetadata::default()
        };
        ScrapedAlbum { metadata, artwork: self.images(&ALBUM_IMAGES), ..ScrapedAlbum::default() }
    }

    fn artist(&self, locale: &ScrapeLocale) -> ScrapedArtist {
        let has_ended = self.text("strDisbanded").as_deref() == Some("Yes");
        let metadata = ArtistMetadata {
            name: self.text("strArtist").unwrap_or_default(),
            biography: self.translated("strBiography", locale),
            formed: self.text("intFormedYear"),
            disbanded: self.text("intDiedYear").filter(|_| has_ended),
            genres: self.list("strGenre"),
            styles: self.list("strStyle"),
            ids: self.ids(&[("idArtist", Provider::AudioDbArtist), ("strMusicBrainzID", Provider::MusicBrainzArtist)]),
            ..ArtistMetadata::default()
        };
        ScrapedArtist { metadata, artwork: self.images(&ARTIST_IMAGES), names: Vec::new() }
    }

    fn album_result(&self, query: &SearchQuery) -> Option<SearchResult> {
        let mut result = self.result("strAlbum", "idAlbum", Provider::AudioDbAlbum, "strAlbumThumb")?;
        result.year = self.number("intYearReleased");
        let artist = self.text("strArtist");
        let years: Vec<u16> = result.year.into_iter().collect();
        rate(&mut result, query, &artist.iter().cloned().collect::<Vec<_>>(), &years, Vec::new());
        result.music = Some(MusicFacts { artist, ..MusicFacts::default() });
        Some(result)
    }

    fn artist_result(&self, query: &SearchQuery) -> Option<SearchResult> {
        let mut result = self.result("strArtist", "idArtist", Provider::AudioDbArtist, "strArtistThumb")?;
        result.year = self.number("intFormedYear");
        result.score = similarity(&query.title, &result.title);
        result.reasons = vec![title_reason(result.score)];
        result.music = Some(MusicFacts {
            note: self.text("strGenre"),
            country: self.text("strCountryCode"),
            ..MusicFacts::default()
        });
        Some(result)
    }

    fn result(&self, title: &str, id: &str, provider: Provider, image: &str) -> Option<SearchResult> {
        Some(SearchResult {
            id: ExternalId { provider, value: self.text(id)? },
            title: self.text(title)?,
            original_title: None,
            year: None,
            overview: None,
            poster_url: self.text(image),
            score: 0.0,
            reasons: Vec::new(),
            music: None,
        })
    }
}

#[derive(Clone)]
pub struct TheAudioDb {
    http: Arc<HttpClient>,
}

impl TheAudioDb {
    /// `key`: that of a supporter, if there is one.
    ///
    /// # Errors
    /// `RejectedKey` for one that cannot be sent. No request is made.
    pub fn new(key: Option<&str>) -> Result<Self, ProviderError> {
        Self::at(key, API_URL)
    }

    /// For tests: another server.
    ///
    /// # Errors
    /// Like [`Self::new`].
    pub fn at(key: Option<&str>, url: &str) -> Result<Self, ProviderError> {
        let key = key.map(str::trim).filter(|key| !key.is_empty()).unwrap_or(FREE_KEY);
        // It becomes part of the path.
        if !key.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Err(ProviderError::RejectedKey);
        }
        let requests = if key == FREE_KEY { FREE_REQUESTS } else { OWN_REQUESTS };
        let config = HttpConfig {
            // Here and not in the paths, as those are logged.
            base_url: format!("{url}/{key}"),
            auth: Auth::Address,
            rate: RateLimit { concurrent: 2, requests, per: Duration::from_mins(1) },
            first_backoff: Duration::from_secs(5),
            limit_text: None,
        };
        Ok(Self { http: Arc::new(HttpClient::new(config)) })
    }

    async fn all(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<Entry>, ProviderError> {
        match self.http.get::<Answer>(path, query).await {
            Ok(answer) => Ok(answer.found.unwrap_or_default()),
            // An unknown id gets an empty list. Only with an unknown key there is no such page.
            Err(ProviderError::NotFound) => Err(ProviderError::RejectedKey),
            Err(error) => Err(error),
        }
    }

    /// `paths`: the kinds of ids it takes with the path for each, the best one first.
    async fn one(&self, paths: [(Provider, &str, &str); 2], ids: &[ExternalId]) -> Result<Entry, ProviderError> {
        for (provider, path, name) in paths {
            if let Some(id) = id_of(ids, &provider)? {
                return self.all(path, &[(name, id)]).await?.into_iter().next().ok_or(ProviderError::NotFound);
            }
        }
        Err(ProviderError::UnsupportedId)
    }
}

#[async_trait]
impl MusicProvider for TheAudioDb {
    fn provider(&self) -> Provider {
        Provider::TheAudioDb
    }

    /// Only by the exact name of the artist. It has no tracks to compare.
    async fn search_albums(&self, query: &SearchQuery) -> Result<Vec<SearchResult>, ProviderError> {
        let Some(artist) = query.artist.as_deref() else { return Ok(Vec::new()) };
        let found = self.all("/searchalbum.php", &[("s", artist), ("a", base_title(&query.title))]).await?;
        Ok(found.iter().filter_map(|entry| entry.album_result(query)).collect())
    }

    async fn search_artists(&self, query: &SearchQuery) -> Result<Vec<SearchResult>, ProviderError> {
        let found = self.all("/search.php", &[("s", &query.title)]).await?;
        Ok(found.iter().filter_map(|entry| entry.artist_result(query)).collect())
    }

    async fn album(
        &self,
        ids: &[ExternalId],
        _query: &SearchQuery,
        locale: &ScrapeLocale,
    ) -> Result<ScrapedAlbum, ProviderError> {
        let paths =
            [(Provider::AudioDbAlbum, "/album.php", "m"), (Provider::MusicBrainzReleaseGroup, "/album-mb.php", "i")];
        Ok(self.one(paths, ids).await?.album(locale))
    }

    async fn artist(&self, ids: &[ExternalId], locale: &ScrapeLocale) -> Result<ScrapedArtist, ProviderError> {
        let paths =
            [(Provider::AudioDbArtist, "/artist.php", "i"), (Provider::MusicBrainzArtist, "/artist-mb.php", "i")];
        Ok(self.one(paths, ids).await?.artist(locale))
    }
}

#[cfg(test)]
mod tests;
