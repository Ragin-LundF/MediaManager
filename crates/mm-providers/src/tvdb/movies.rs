use async_trait::async_trait;
use mm_domain::artwork::ArtworkCandidate;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::scraped::{ScrapedMovie, SearchResult};

use super::answers::{Answer, Details};
use super::{Kind, Tvdb, convert};
use crate::error::ProviderError;
use crate::provider::{MovieProvider, ScrapeLocale, SearchQuery};

impl Tvdb {
    async fn movie_details(&self, id: &ExternalId) -> Result<Details, ProviderError> {
        let id = self.resolve(Kind::Movie, id).await?;
        let answer: Answer<Details> =
            self.get(&format!("/movies/{id}/extended"), &[("meta", "translations"), ("short", "false")]).await?;
        Ok(answer.data)
    }
}

#[async_trait]
impl MovieProvider for Tvdb {
    fn provider(&self) -> Provider {
        Provider::Tvdb
    }

    async fn search_movies(
        &self,
        query: &SearchQuery,
        locale: &ScrapeLocale,
    ) -> Result<Vec<SearchResult>, ProviderError> {
        self.search(Kind::Movie, query, locale).await
    }

    async fn lookup_movie(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<SearchResult, ProviderError> {
        Ok(convert::result(&self.movie_details(id).await?, locale))
    }

    async fn movie(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<ScrapedMovie, ProviderError> {
        Ok(convert::movie(self.movie_details(id).await?, locale))
    }

    async fn movie_artwork(
        &self,
        id: &ExternalId,
        locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError> {
        Ok(self.movie(id, locale).await?.artwork)
    }
}
