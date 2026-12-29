//! fanart.tv: images of movies, sets, shows, seasons and artists. No metadata.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::scraped::{ScrapedSeason, ScrapedShow};
use reqwest::header::{HeaderMap, HeaderValue};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::error::ProviderError;
use crate::http::{Auth, HttpClient, HttpConfig, RateLimit};
use crate::matching::similarity;
use crate::provider::{ArtworkProvider, ScrapeLocale};
use crate::text::filled;

pub const FANART_TV_ATTRIBUTION: &str = "Images provided by fanart.tv.";
pub const FANART_TV_URL: &str = "https://fanart.tv";

const API_URL: &str = "https://webservice.fanart.tv/v3.2";
/// fanart.tv names no numbers.
const RATE: RateLimit = RateLimit { concurrent: 4, requests: 10, per: Duration::from_secs(1) };

/// The lists of an answer; the better one of a kind comes first.
const MOVIE_LISTS: [(&str, ArtworkKind); 10] = [
    ("movieposter", ArtworkKind::Poster),
    ("movie4kbackground", ArtworkKind::Fanart),
    ("moviebackground", ArtworkKind::Fanart),
    ("moviebanner", ArtworkKind::Banner),
    ("moviethumb", ArtworkKind::Landscape),
    ("hdmovielogo", ArtworkKind::Clearlogo),
    ("movielogo", ArtworkKind::Clearlogo),
    ("hdmovieclearart", ArtworkKind::Clearart),
    ("movieart", ArtworkKind::Clearart),
    ("moviedisc", ArtworkKind::Disc),
];
const SHOW_LISTS: [(&str, ArtworkKind); 10] = [
    ("tvposter", ArtworkKind::Poster),
    ("show4kbackground", ArtworkKind::Fanart),
    ("showbackground", ArtworkKind::Fanart),
    ("tvbanner", ArtworkKind::Banner),
    ("tvthumb", ArtworkKind::Landscape),
    ("hdtvlogo", ArtworkKind::Clearlogo),
    ("clearlogo", ArtworkKind::Clearlogo),
    ("hdclearart", ArtworkKind::Clearart),
    ("clearart", ArtworkKind::Clearart),
    ("characterart", ArtworkKind::Characterart),
];
const ARTIST_LISTS: [(&str, ArtworkKind); 5] = [
    ("artistthumb", ArtworkKind::Poster),
    ("artistbackground", ArtworkKind::Fanart),
    ("hdmusiclogo", ArtworkKind::Clearlogo),
    ("musiclogo", ArtworkKind::Clearlogo),
    ("musicbanner", ArtworkKind::Banner),
];
const SEASON_LISTS: [(&str, ArtworkKind); 3] = [
    ("seasonposter", ArtworkKind::Poster),
    ("seasonbanner", ArtworkKind::Banner),
    ("seasonthumb", ArtworkKind::Landscape),
];

/// All numbers are texts.
#[derive(Deserialize)]
struct Image {
    url: String,
    lang: Option<String>,
    likes: Option<String>,
    width: Option<String>,
    height: Option<String>,
    season: Option<String>,
}

type Lists = Map<String, Value>;

#[derive(Clone)]
pub struct FanartTv {
    http: Arc<HttpClient>,
}

impl FanartTv {
    /// `key` is a project key, which fanart.tv asks for, and after a space the personal key if there is one: with it, new
    /// images come earlier.
    ///
    /// # Errors
    /// `MissingKey` for a blank key, `RejectedKey` for one that cannot be sent. No request is made.
    pub fn new(key: &str) -> Result<Self, ProviderError> {
        Self::with_url(key, API_URL)
    }

    fn with_url(key: &str, base_url: &str) -> Result<Self, ProviderError> {
        let mut headers = HeaderMap::new();
        for (name, key) in ["api-key", "client-key"].into_iter().zip(key.split_whitespace()) {
            let mut key = HeaderValue::from_str(key).map_err(|_| ProviderError::RejectedKey)?;
            key.set_sensitive(true);
            headers.insert(name, key);
        }
        if headers.is_empty() {
            return Err(ProviderError::MissingKey);
        }
        let config = HttpConfig {
            base_url: base_url.to_owned(),
            auth: Auth::Headers(headers),
            rate: RATE,
            first_backoff: Duration::from_secs(1),
            limit_text: None,
        };
        Ok(Self { http: Arc::new(HttpClient::new(config)) })
    }

    /// `known`: the providers whose ids this address takes, the best one first.
    async fn get(&self, path: &str, known: &[Provider], ids: &[ExternalId]) -> Result<Lists, ProviderError> {
        let id = known.iter().find_map(|provider| ids.iter().find(|id| id.provider == *provider));
        // The id can come from a file, and it becomes part of the path.
        let id = id.map(|id| id.value.trim()).filter(|id| !id.is_empty());
        let id = id.filter(|id| id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'));
        self.http.get(&format!("/{path}/{}", id.ok_or(ProviderError::UnsupportedId)?), &[]).await
    }
}

#[async_trait]
impl ArtworkProvider for FanartTv {
    async fn movie_artwork(
        &self,
        ids: &[ExternalId],
        locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError> {
        let lists = self.get("movies", &[Provider::Tmdb, Provider::Imdb], ids).await?;
        Ok(sorted(images(&lists, &MOVIE_LISTS), locale))
    }

    /// Sets are listed among the movies, by the id of the collection. A movie can have the same id.
    async fn set_artwork(
        &self,
        name: &str,
        ids: &[ExternalId],
        locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError> {
        let lists = self.get("movies", &[Provider::Tmdb], ids).await?;
        let found = lists.get("name").and_then(Value::as_str).unwrap_or_default();
        if similarity(name, found) < 1.0 {
            return Err(ProviderError::NotFound);
        }
        Ok(sorted(images(&lists, &MOVIE_LISTS), locale))
    }

    async fn show_artwork(&self, ids: &[ExternalId], locale: &ScrapeLocale) -> Result<ScrapedShow, ProviderError> {
        let lists = self.get("tv", &[Provider::Tvdb], ids).await?;
        let mut seasons: Vec<ScrapedSeason> = Vec::new();
        for (season, image) in images(&lists, &SEASON_LISTS) {
            // "all" stands for the show as a whole.
            let Some(number) = season.and_then(|season| season.parse().ok()) else { continue };
            match seasons.iter_mut().find(|season| season.number == number) {
                Some(season) => season.artwork.push(image),
                None => seasons.push(ScrapedSeason { number, artwork: vec![image], ..ScrapedSeason::default() }),
            }
        }
        for season in &mut seasons {
            season.artwork = by_language(std::mem::take(&mut season.artwork), locale);
        }
        let artwork = sorted(images(&lists, &SHOW_LISTS), locale);
        Ok(ScrapedShow { artwork, seasons, ..ScrapedShow::default() })
    }

    async fn artist_artwork(
        &self,
        ids: &[ExternalId],
        locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError> {
        let lists = self.get("music", &[Provider::MusicBrainzArtist], ids).await?;
        Ok(sorted(images(&lists, &ARTIST_LISTS), locale))
    }
}

/// The images of these lists with their season, the most liked ones of each list first.
fn images(lists: &Lists, kinds: &[(&str, ArtworkKind)]) -> Vec<(Option<String>, ArtworkCandidate)> {
    let mut found = Vec::new();
    for (name, kind) in kinds {
        let list = lists.get(*name).and_then(Value::as_array).into_iter().flatten();
        let mut images: Vec<Image> = list.filter_map(|image| Image::deserialize(image).ok()).collect();
        images.sort_by_key(|image| std::cmp::Reverse(number(image.likes.as_ref())));
        found.extend(images.into_iter().map(|image| (image.season.clone(), candidate(*kind, image))));
    }
    found
}

fn candidate(kind: ArtworkKind, image: Image) -> ArtworkCandidate {
    ArtworkCandidate {
        kind,
        provider: Provider::FanartTv,
        // Smaller copies have the same address in another folder.
        preview_url: image.url.contains("/fanart/").then(|| image.url.replacen("/fanart/", "/bigpreview/", 1)),
        url: image.url,
        width: number(image.width.as_ref()),
        height: number(image.height.as_ref()),
        language: filled(image.lang).filter(|language| language != "00"),
        votes: number(image.likes.as_ref()).unwrap_or(0),
    }
}

fn number(text: Option<&String>) -> Option<u32> {
    text?.parse().ok()
}

fn sorted(images: Vec<(Option<String>, ArtworkCandidate)>, locale: &ScrapeLocale) -> Vec<ArtworkCandidate> {
    by_language(images.into_iter().map(|(_, image)| image).collect(), locale)
}

fn by_language(mut images: Vec<ArtworkCandidate>, locale: &ScrapeLocale) -> Vec<ArtworkCandidate> {
    let rank = |image: &ArtworkCandidate| locale.rank(image.language.as_deref());
    images.retain(|image| rank(image) < 3);
    images.sort_by_key(rank);
    images
}

#[cfg(test)]
mod tests;
