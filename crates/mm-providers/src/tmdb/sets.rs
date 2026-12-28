use async_trait::async_trait;
use mm_domain::metadata::ExternalId;
use mm_domain::movies::SetMovie;
use mm_domain::scraped::{ScrapedMovieSet, SearchResult};

use super::answers::{CollectionDetails, Images, Item};
use super::search::Kind;
use super::{Tmdb, image_languages, images, tmdb_id};
use crate::error::ProviderError;
use crate::provider::{MovieSetProvider, ScrapeLocale, SearchQuery};
use crate::text::{date, filled};

#[async_trait]
impl MovieSetProvider for Tmdb {
    async fn search_sets(
        &self,
        query: &SearchQuery,
        locale: &ScrapeLocale,
    ) -> Result<Vec<SearchResult>, ProviderError> {
        self.search(Kind::Set, query, locale).await
    }

    async fn movie_set(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<ScrapedMovieSet, ProviderError> {
        let path = format!("/collection/{}", self.resolve(Kind::Set, id).await?);
        let details: CollectionDetails = self.http.get(&path, &[("language", &locale.language)]).await?;
        let languages = image_languages(locale);
        let images: Images =
            self.http.get(&format!("{path}/images"), &[("include_image_language", languages.as_str())]).await?;

        let mut name = filled(details.name);
        let mut plot = filled(details.overview);
        if (name.is_none() || plot.is_none()) && locale.language != locale.fallback_language {
            let fallback: CollectionDetails = self.http.get(&path, &[("language", &locale.fallback_language)]).await?;
            name = name.or_else(|| filled(fallback.name));
            plot = plot.or_else(|| filled(fallback.overview));
        }
        Ok(ScrapedMovieSet {
            name: name.unwrap_or_default(),
            plot,
            ids: vec![tmdb_id(details.id)],
            movies: movies(details.parts),
            artwork: images::candidates(
                images,
                details.poster_path.as_deref(),
                details.backdrop_path.as_deref(),
                locale,
            ),
        })
    }

    async fn set_movies(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<Vec<SetMovie>, ProviderError> {
        let path = format!("/collection/{}", self.resolve(Kind::Set, id).await?);
        let details: CollectionDetails = self.http.get(&path, &[("language", &locale.language)]).await?;
        Ok(movies(details.parts))
    }
}

fn movies(parts: Option<Vec<Item>>) -> Vec<SetMovie> {
    let movie = |part: Item| {
        let title = filled(part.title).or_else(|| filled(part.original_title))?;
        Some(SetMovie { id: tmdb_id(part.id), title, release_date: date(part.release_date.as_deref()) })
    };
    parts.unwrap_or_default().into_iter().filter_map(movie).collect()
}
