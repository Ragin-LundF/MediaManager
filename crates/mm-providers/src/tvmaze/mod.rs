//! `TVmaze`: TV only, no key, texts in English. Titles exist for other countries.

mod answers;
mod convert;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::scraped::{ScrapedShow, SearchResult};

use crate::error::ProviderError;
use crate::http::{Auth, HttpClient, HttpConfig, RateLimit};
use crate::matching::{self, Candidate, MAX_DETAILED};
use crate::provider::{ArtworkTarget, ScrapeLocale, SearchQuery, ShowProvider};
use answers::{Aka, Episode, Hit, Image, Season, Show};

/// `TVmaze` data is under CC BY-SA 4.0, which asks for the source and a link to it.
pub const TVMAZE_ATTRIBUTION: &str = "TV data provided by TVmaze, licensed under CC BY-SA 4.0.";
pub const TVMAZE_URL: &str = "https://www.tvmaze.com";
pub const TVMAZE_LICENCE_URL: &str = "https://creativecommons.org/licenses/by-sa/4.0/";

const API_URL: &str = "https://api.tvmaze.com";
/// `TVmaze` allows at least 20 requests in 10 seconds; the reserve covers their way through the network.
const RATE: RateLimit = RateLimit { concurrent: 4, requests: 19, per: Duration::from_millis(10_500) };

#[derive(Clone)]
pub struct TvMaze {
    http: Arc<HttpClient>,
}

impl Default for TvMaze {
    fn default() -> Self {
        Self::with_url(API_URL)
    }
}

impl TvMaze {
    fn with_url(base_url: &str) -> Self {
        let config = HttpConfig {
            base_url: base_url.to_owned(),
            auth: Auth::None,
            rate: RATE,
            first_backoff: Duration::from_secs(2),
            limit_text: None,
        };
        Self { http: Arc::new(HttpClient::new(config)) }
    }

    async fn find(&self, id: &ExternalId) -> Result<Show, ProviderError> {
        let parameter = match id.provider {
            Provider::Tvmaze => return self.http.get(&format!("/shows/{}", number(id)?), &[]).await,
            Provider::Imdb => "imdb",
            Provider::Tvdb => "thetvdb",
            _ => return Err(ProviderError::UnsupportedId),
        };
        self.http.get("/lookup/shows", &[(parameter, id.value.trim())]).await
    }

    async fn resolve(&self, id: &ExternalId) -> Result<u64, ProviderError> {
        if id.provider == Provider::Tvmaze { number(id) } else { Ok(self.find(id).await?.id) }
    }
}

#[async_trait]
impl ShowProvider for TvMaze {
    fn provider(&self) -> Provider {
        Provider::Tvmaze
    }

    async fn search_shows(
        &self,
        query: &SearchQuery,
        _locale: &ScrapeLocale,
    ) -> Result<Vec<SearchResult>, ProviderError> {
        if query.title.trim().is_empty() {
            return Ok(Vec::new());
        }
        let hits: Vec<Hit> = self.http.get("/search/shows", &[("q", &query.title)]).await?;
        let mut candidates: Vec<Candidate> = hits.into_iter().map(|hit| convert::candidate(hit.show)).collect();
        for candidate in &mut candidates {
            candidate.rate(query);
        }
        matching::sort(&mut candidates);
        // The search finds a show by its titles in other countries but does not tell them.
        if matching::needs_details(&candidates) {
            for candidate in candidates.iter_mut().take(MAX_DETAILED) {
                let akas: Vec<Aka> = self.http.get(&format!("/shows/{}/akas", candidate.result.id.value), &[]).await?;
                candidate.alternative_titles = akas.into_iter().map(|aka| aka.name).collect();
                candidate.rate(query);
            }
            matching::sort(&mut candidates);
        }
        Ok(candidates.into_iter().map(|candidate| candidate.result).collect())
    }

    async fn lookup_show(&self, id: &ExternalId, _locale: &ScrapeLocale) -> Result<SearchResult, ProviderError> {
        Ok(SearchResult { score: 1.0, ..convert::candidate(self.find(id).await?).result })
    }

    async fn show(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<ScrapedShow, ProviderError> {
        let path = format!("/shows/{}", self.resolve(id).await?);
        let embedded = ["akas", "cast", "crew", "images", "seasons"].map(|name| ("embed[]", name));
        let episodes_path = format!("{path}/episodes");
        let (show, episodes): (Show, Vec<Episode>) =
            tokio::try_join!(self.http.get(&path, &embedded), self.http.get(&episodes_path, &[("specials", "1")]))?;
        Ok(convert::show(show, episodes, locale))
    }

    async fn show_artwork(
        &self,
        id: &ExternalId,
        target: ArtworkTarget,
        _locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError> {
        let show = format!("/shows/{}", self.resolve(id).await?);
        match target {
            ArtworkTarget::Show => {
                let images: Vec<Image> = self.http.get(&format!("{show}/images"), &[]).await?;
                Ok(convert::artwork(images))
            }
            ArtworkTarget::Season(number) => {
                let seasons: Vec<Season> = self.http.get(&format!("{show}/seasons"), &[]).await?;
                let season = seasons.into_iter().find(|season| season.number == number);
                let image = season.ok_or(ProviderError::NotFound)?.image;
                Ok(convert::single_image(ArtworkKind::Poster, image))
            }
            ArtworkTarget::Episode(number) => {
                let (season, episode) = (number.season.to_string(), number.episode.to_string());
                let query = [("season", season.as_str()), ("number", &episode)];
                let episode: Episode = self.http.get(&format!("{show}/episodebynumber"), &query).await?;
                Ok(convert::single_image(ArtworkKind::Thumb, episode.image))
            }
        }
    }
}

fn number(id: &ExternalId) -> Result<u64, ProviderError> {
    id.value.trim().parse().map_err(|_| ProviderError::UnsupportedId)
}

#[cfg(test)]
mod tests;
