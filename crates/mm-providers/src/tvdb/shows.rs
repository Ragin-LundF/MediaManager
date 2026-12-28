use std::collections::HashMap;

use async_trait::async_trait;
use mm_domain::artwork::ArtworkCandidate;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::scraped::{ScrapedShow, SearchResult};
use mm_domain::tv::{AlternativeOrder, EpisodeNumber, OrderKind};

use super::answers::{Answer, Details, Episode, Episodes};
use super::{Kind, Tvdb, convert, languages};
use crate::error::ProviderError;
use crate::provider::{ArtworkTarget, Numbering, ScrapeLocale, SearchQuery, ShowProvider};
use crate::text::filled;

/// A page has 500 episodes.
const MAX_PAGES: u32 = 40;

impl Tvdb {
    async fn show_details(&self, id: u64) -> Result<Details, ProviderError> {
        let path = format!("/series/{id}/extended");
        let answer: Answer<Details> = self.get(&path, &[("meta", "translations"), ("short", "false")]).await?;
        Ok(answer.data)
    }

    /// `order`: "official" is that of the first broadcast. A language can follow, as in "official/deu"; else the texts are
    /// the original ones.
    async fn episodes(&self, show: u64, order: &str) -> Result<Vec<Episode>, ProviderError> {
        let mut episodes = Vec::new();
        for page in 0..MAX_PAGES {
            let path = format!("/series/{show}/episodes/{order}");
            let answer: Answer<Episodes> = self.get(&path, &[("page", &page.to_string())]).await?;
            episodes.extend(answer.data.episodes);
            if answer.links.and_then(|links| filled(links.next)).is_none() {
                break;
            }
        }
        Ok(episodes)
    }

    /// The episodes with the texts of the first language that has them. An original title is the last resort, but only
    /// where another language than that of the library is fine too.
    async fn translated_episodes(&self, show: u64, locale: &ScrapeLocale) -> Result<Vec<Episode>, ProviderError> {
        let mut episodes = self.episodes(show, "official").await?;
        let mut originals = Vec::new();
        for episode in &mut episodes {
            originals.push(episode.name.take());
            episode.overview = None;
        }
        let languages = languages(locale);
        for language in &languages {
            let is_done =
                episodes.iter().all(|episode| filled(episode.name.clone()).is_some() && episode.overview.is_some());
            if is_done {
                break;
            }
            let translated = match self.episodes(show, &format!("official/{language}")).await {
                // Not a language of this show.
                Err(ProviderError::NotFound) => continue,
                translated => translated?,
            };
            let mut translated: HashMap<u64, Episode> =
                translated.into_iter().map(|episode| (episode.id, episode)).collect();
            for episode in &mut episodes {
                let Some(found) = translated.remove(&episode.id) else { continue };
                episode.name = episode.name.take().or(filled(found.name));
                episode.overview = episode.overview.take().or(filled(found.overview));
            }
        }
        if languages.len() > 1 {
            for (episode, original) in episodes.iter_mut().zip(originals) {
                episode.name = episode.name.take().or(original);
            }
        }
        Ok(episodes)
    }
}

#[async_trait]
impl ShowProvider for Tvdb {
    fn provider(&self) -> Provider {
        Provider::Tvdb
    }

    async fn search_shows(
        &self,
        query: &SearchQuery,
        locale: &ScrapeLocale,
    ) -> Result<Vec<SearchResult>, ProviderError> {
        self.search(Kind::Show, query, locale).await
    }

    async fn lookup_show(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<SearchResult, ProviderError> {
        let id = self.resolve(Kind::Show, id).await?;
        Ok(convert::result(&self.show_details(id).await?, locale))
    }

    async fn show(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<ScrapedShow, ProviderError> {
        let id = self.resolve(Kind::Show, id).await?;
        let (details, episodes) = tokio::try_join!(self.show_details(id), self.translated_episodes(id, locale))?;
        Ok(convert::show(details, episodes, locale))
    }

    async fn orders(&self, id: &ExternalId) -> Result<Vec<AlternativeOrder>, ProviderError> {
        let id = self.resolve(Kind::Show, id).await?;
        let mut orders: Vec<AlternativeOrder> = Vec::new();
        // Only an order that is used has seasons.
        for order in self.show_details(id).await?.seasons.into_iter().filter_map(|season| season.order) {
            let Some((id, kind)) = order.name.and_then(|name| order_kind(&name).map(|kind| (name, kind))) else {
                continue;
            };
            if orders.iter().all(|known| known.id != id) {
                let name = filled(order.label).unwrap_or_else(|| id.clone());
                orders.push(AlternativeOrder { provider: Provider::Tvdb, id, name, kind });
            }
        }
        Ok(orders)
    }

    async fn numbering(&self, id: &ExternalId, order: &str) -> Result<Numbering, ProviderError> {
        let id = self.resolve(Kind::Show, id).await?;
        let episodes = self.episodes(id, order).await?.into_iter().filter_map(|episode| {
            let number = EpisodeNumber { season: episode.season_number?, episode: episode.number? };
            Some((episode.id.to_string(), number))
        });
        // The seasons have no names of their own.
        Ok(Numbering { seasons: Vec::new(), episodes: episodes.collect() })
    }

    async fn show_artwork(
        &self,
        id: &ExternalId,
        target: ArtworkTarget,
        locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError> {
        let id = self.resolve(Kind::Show, id).await?;
        if let ArtworkTarget::Episode(wanted) = target {
            let (season, number) = (wanted.season.to_string(), wanted.episode.to_string());
            let query = [("page", "0"), ("season", season.as_str()), ("episodeNumber", &number)];
            let answer: Answer<Episodes> = self.get(&format!("/series/{id}/episodes/official"), &query).await?;
            let is_wanted = |episode: &Episode| {
                episode.season_number == Some(wanted.season) && episode.number == Some(wanted.episode)
            };
            let episode = answer.data.episodes.into_iter().find(is_wanted).ok_or(ProviderError::NotFound)?;
            return Ok(convert::still(episode.image));
        }
        let show = convert::show(self.show_details(id).await?, Vec::new(), locale);
        let ArtworkTarget::Season(number) = target else { return Ok(show.artwork) };
        let season = show.seasons.into_iter().find(|season| season.number == number);
        season.map(|season| season.artwork).ok_or(ProviderError::NotFound)
    }
}

/// `None` for the usual order.
fn order_kind(name: &str) -> Option<OrderKind> {
    Some(match name {
        "dvd" | "altdvd" => OrderKind::Dvd,
        "absolute" => OrderKind::Absolute,
        "alternate" | "alttwo" => OrderKind::Alternate,
        "regional" => OrderKind::Regional,
        _ => return None,
    })
}
