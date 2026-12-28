use std::collections::HashMap;

use async_trait::async_trait;
use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::metadata::{Certification, ExternalId, PersonRole, Provider};
use mm_domain::scraped::{ScrapedEpisode, ScrapedSeason, ScrapedShow, SearchResult};
use mm_domain::tv::{
    AlternativeOrder, EpisodeMetadata, EpisodeNumber, EpisodeNumbers, OrderKind, SeasonMetadata, ShowMetadata,
    ShowStatus,
};
use tokio::task::JoinSet;

use super::answers::{ContentRating, Details, EpisodeDetails, EpisodeGroupDetails, EpisodeGroups, SeasonDetails};
use super::search::Kind;
use super::texts::{Texts, certification, ids, ratings, trailers};
use super::{Tmdb, image_languages, images, people, tmdb_id};
use crate::error::ProviderError;
use crate::provider::{ArtworkTarget, Numbering, ScrapeLocale, SearchQuery, ShowProvider};
use crate::text::{date, filled, is_generic_name, year};

const APPENDED: &str = "aggregate_credits,content_ratings,external_ids,images,translations,videos";
/// TMDB lists everyone who was ever in the show, but the guests belong to their episodes.
const MAX_CAST: usize = 50;

#[async_trait]
impl ShowProvider for Tmdb {
    fn provider(&self) -> Provider {
        Provider::Tmdb
    }

    async fn search_shows(
        &self,
        query: &SearchQuery,
        locale: &ScrapeLocale,
    ) -> Result<Vec<SearchResult>, ProviderError> {
        self.search(Kind::Show, query, locale).await
    }

    async fn lookup_show(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<SearchResult, ProviderError> {
        self.lookup(Kind::Show, id, locale).await
    }

    async fn show(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<ScrapedShow, ProviderError> {
        let id = self.resolve(Kind::Show, id).await?;
        let languages = image_languages(locale);
        let query = [
            ("language", locale.language.as_str()),
            ("append_to_response", APPENDED),
            ("include_image_language", &languages),
            ("include_video_language", &languages),
        ];
        let details: Details = self.http.get(&format!("/tv/{id}"), &query).await?;

        // Dropping the set, and so this future, stops the open requests.
        let mut requests = JoinSet::new();
        for season in &details.seasons {
            let (tmdb, locale, number) = (self.clone(), locale.clone(), season.season_number);
            requests.spawn(async move { tmdb.season(id, number, &locale).await });
        }
        let mut found = Vec::new();
        while let Some(season) = requests.join_next().await {
            match season.expect("the task is not aborted and does not panic") {
                // Listed for the show but removed since.
                Err(ProviderError::NotFound) => {}
                season => found.push(season?),
            }
        }
        found.sort_by_key(|(season, _)| season.number);

        let mut scraped = show(details, locale);
        for (season, episodes) in found {
            scraped.seasons.push(season);
            scraped.episodes.extend(episodes);
        }
        Ok(scraped)
    }

    async fn orders(&self, id: &ExternalId) -> Result<Vec<AlternativeOrder>, ProviderError> {
        let id = self.resolve(Kind::Show, id).await?;
        let groups: EpisodeGroups = self.http.get(&format!("/tv/{id}/episode_groups"), &[]).await?;
        let orders = groups.results.into_iter().filter(|group| group.episode_count > 0).filter_map(|group| {
            let kind = order_kind(group.kind)?;
            Some(AlternativeOrder { provider: Provider::Tmdb, id: group.id, name: group.name, kind })
        });
        Ok(orders.collect())
    }

    async fn numbering(&self, _: &ExternalId, order: &str) -> Result<Numbering, ProviderError> {
        let details: EpisodeGroupDetails = self.http.get(&format!("/tv/episode_group/{order}"), &[]).await?;
        let mut numbering = Numbering::default();
        // Users fill these lists: a place can be there twice, also that of a season.
        let mut last: HashMap<u32, u32> = HashMap::new();
        for mut season in details.groups.into_iter().filter(|season| !season.episodes.is_empty()) {
            let number = season.order;
            let last = last.entry(number).or_default();
            season.episodes.sort_by_key(|episode| episode.order);
            for episode in season.episodes {
                numbering.episodes.entry(episode.id.to_string()).or_insert_with(|| {
                    *last = last.saturating_add(1).max(episode.order.saturating_add(1));
                    EpisodeNumber { season: number, episode: *last }
                });
            }
            numbering.seasons.extend(own_name(season.name, number).map(|name| (number, name)));
        }
        Ok(numbering)
    }

    async fn show_artwork(
        &self,
        id: &ExternalId,
        target: ArtworkTarget,
        locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError> {
        let show = format!("/tv/{}", self.resolve(Kind::Show, id).await?);
        let path = match target {
            ArtworkTarget::Show => format!("{show}/images"),
            ArtworkTarget::Season(number) => format!("{show}/season/{number}/images"),
            ArtworkTarget::Episode(EpisodeNumber { season, episode }) => {
                format!("{show}/season/{season}/episode/{episode}/images")
            }
        };
        self.images(&path, locale).await
    }
}

impl Tmdb {
    async fn season(
        &self,
        show: u64,
        number: u32,
        locale: &ScrapeLocale,
    ) -> Result<(ScrapedSeason, Vec<ScrapedEpisode>), ProviderError> {
        let path = format!("/tv/{show}/season/{number}");
        let languages = image_languages(locale);
        let query = [
            ("language", locale.language.as_str()),
            ("append_to_response", "images"),
            ("include_image_language", &languages),
        ];
        let mut season: SeasonDetails = self.http.get(&path, &query).await?;
        // The translations of a season do not include its episodes.
        if locale.language != locale.fallback_language && season.episodes.iter().any(lacks_text) {
            let fallback: SeasonDetails =
                self.http.get(&path, &[("language", locale.fallback_language.as_str())]).await?;
            fill_from(&mut season, fallback);
        }
        Ok(convert_season(season, number, locale))
    }
}

fn lacks_text(episode: &EpisodeDetails) -> bool {
    has_no_title(episode) || filled(episode.overview.clone()).is_none()
}

/// TMDB names an episode without a title "Episode 5".
fn has_no_title(episode: &EpisodeDetails) -> bool {
    filled(episode.name.clone()).is_none_or(|name| is_generic_name(&name, episode.episode_number))
}

fn fill_from(season: &mut SeasonDetails, fallback: SeasonDetails) {
    season.overview = filled(season.overview.take()).or(fallback.overview);
    for other in fallback.episodes {
        let Some(episode) = season.episodes.iter_mut().find(|own| own.episode_number == other.episode_number) else {
            continue;
        };
        if has_no_title(episode) && !has_no_title(&other) {
            episode.name = other.name;
        }
        episode.overview = filled(episode.overview.take()).or(other.overview);
    }
}

fn convert_season(details: SeasonDetails, number: u32, locale: &ScrapeLocale) -> (ScrapedSeason, Vec<ScrapedEpisode>) {
    let season = ScrapedSeason {
        number,
        metadata: SeasonMetadata {
            title: own_name(details.name, number).unwrap_or_default(),
            plot: filled(details.overview),
            first_aired: date(details.air_date.as_deref()),
            ids: vec![tmdb_id(details.id)],
        },
        artwork: images::candidates(details.images, details.poster_path.as_deref(), None, locale),
    };
    (season, details.episodes.into_iter().map(|episode| convert_episode(episode, number)).collect())
}

/// Every show has "Season 1" and "Specials".
fn own_name(name: Option<String>, season: u32) -> Option<String> {
    filled(name).filter(|name| season != 0 && !is_generic_name(name, season))
}

fn order_kind(kind: u32) -> Option<OrderKind> {
    Some(match kind {
        1 => OrderKind::Aired,
        2 => OrderKind::Absolute,
        3 => OrderKind::Dvd,
        4 => OrderKind::Digital,
        5 => OrderKind::StoryArc,
        6 => OrderKind::Production,
        7 => OrderKind::Tv,
        _ => return None,
    })
}

fn convert_episode(details: EpisodeDetails, season: u32) -> ScrapedEpisode {
    let still = details.still_path.as_deref().map(|path| images::main_image(ArtworkKind::Thumb, path));
    ScrapedEpisode {
        numbers: EpisodeNumbers {
            aired: Some(EpisodeNumber { season, episode: details.episode_number }),
            ..Default::default()
        },
        artwork: still.into_iter().collect(),
        metadata: EpisodeMetadata {
            title: filled(details.name).unwrap_or_default(),
            plot: filled(details.overview),
            first_aired: date(details.air_date.as_deref()),
            runtime_minutes: details.runtime.filter(|minutes| *minutes > 0),
            ratings: ratings(details.vote_average, details.vote_count),
            ids: vec![tmdb_id(details.id)],
            cast: people::cast(details.guest_stars, PersonRole::GuestStar),
            crew: people::crew(details.crew),
            ..Default::default()
        },
    }
}

/// The show without its seasons.
fn show(mut details: Details, locale: &ScrapeLocale) -> ScrapedShow {
    let texts = Texts::take(&mut details, locale);
    let first_aired = date(details.release_date.as_deref());
    let status = details.status.as_deref().and_then(show_status);
    let is_over = matches!(status, Some(ShowStatus::Ended | ShowStatus::Canceled));
    let last_runtime = details.last_episode_to_air.and_then(|episode| episode.runtime);
    let mut cast = people::cast(details.aggregate_credits.cast, PersonRole::Actor);
    cast.truncate(MAX_CAST);
    let mut studios: Vec<String> = Vec::new();
    for studio in details.networks.into_iter().chain(details.production_companies) {
        if !studios.contains(&studio.name) {
            studios.push(studio.name);
        }
    }
    ScrapedShow {
        artwork: images::candidates(
            details.images,
            details.poster_path.as_deref(),
            details.backdrop_path.as_deref(),
            locale,
        ),
        metadata: ShowMetadata {
            title: texts.title,
            original_title: texts.original_title,
            tagline: texts.tagline,
            plot: texts.overview,
            year: year(first_aired),
            first_aired,
            ended: date(details.last_air_date.as_deref()).filter(|_| is_over),
            status,
            runtime_minutes: details.episode_run_time.first().copied().or(last_runtime).filter(|minutes| *minutes > 0),
            certification: show_certification(details.content_ratings.results, &locale.certification_country),
            genres: details.genres.into_iter().map(|genre| genre.name).collect(),
            studios,
            countries: details.origin_country,
            ratings: ratings(details.vote_average, details.vote_count),
            ids: ids(details.id, details.external_ids),
            cast,
            crew: details.created_by.into_iter().map(|credit| people::person(credit, PersonRole::Creator)).collect(),
            trailers: trailers(details.videos.results, locale),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn show_status(status: &str) -> Option<ShowStatus> {
    match status {
        "Returning Series" => Some(ShowStatus::Continuing),
        "Planned" | "In Production" | "Pilot" => Some(ShowStatus::Planned),
        "Ended" => Some(ShowStatus::Ended),
        "Canceled" => Some(ShowStatus::Canceled),
        _ => None,
    }
}

fn show_certification(ratings: Vec<ContentRating>, country: &str) -> Option<Certification> {
    let mut ratings = ratings.into_iter().filter(|rating| rating.iso_3166_1 == country);
    let value = ratings.find_map(|rating| filled(rating.rating))?;
    Some(certification(country, &value))
}
