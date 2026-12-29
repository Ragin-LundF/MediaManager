//! Search and lookup, alike for movies, shows and collections.

use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::scraped::SearchResult;

use super::answers::{Found, Item, Page, RatingDetails};
use super::{Tmdb, images, tmdb_id};
use crate::error::ProviderError;
use crate::matching::{self, Candidate, MAX_DETAILED};
use crate::provider::{ScrapeLocale, SearchQuery};
use crate::text::{date, filled, year};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Movie,
    Show,
    Set,
}

impl Kind {
    pub fn path(self) -> &'static str {
        match self {
            Self::Movie => "movie",
            Self::Show => "tv",
            Self::Set => "collection",
        }
    }
}

impl Tmdb {
    pub(super) async fn search(
        &self,
        kind: Kind,
        query: &SearchQuery,
        locale: &ScrapeLocale,
    ) -> Result<Vec<SearchResult>, ProviderError> {
        if query.title.trim().is_empty() {
            return Ok(Vec::new());
        }
        let mut candidates = Vec::new();
        // The year finds common titles that are not on the first page without it, but a wrong year hides the item.
        if let Some(year) = query.year.filter(|_| kind != Kind::Set) {
            self.add_page(&mut candidates, kind, query, Some(year), locale).await?;
        }
        if matching::needs_details(&candidates) {
            self.add_page(&mut candidates, kind, query, None, locale).await?;
        }
        if kind != Kind::Set && matching::needs_details(&candidates) {
            self.rate_details(&mut candidates, kind, query).await?;
        }
        Ok(candidates.into_iter().map(|candidate| candidate.result).collect())
    }

    async fn add_page(
        &self,
        candidates: &mut Vec<Candidate>,
        kind: Kind,
        query: &SearchQuery,
        year: Option<u16>,
        locale: &ScrapeLocale,
    ) -> Result<(), ProviderError> {
        let year = year.map(|year| year.to_string());
        let mut parameters = vec![("query", query.title.as_str()), ("language", &locale.language)];
        if let Some(year) = &year {
            parameters.push((if kind == Kind::Show { "first_air_date_year" } else { "year" }, year));
        }
        let page: Page = self.http.get(&format!("/search/{}", kind.path()), &parameters).await?;
        for item in page.results {
            let result = search_result(item);
            if candidates.iter().any(|known| known.result.id == result.id) {
                continue;
            }
            let mut candidate = Candidate { result, alternative_titles: Vec::new(), runtime_minutes: None };
            candidate.rate(query);
            candidates.push(candidate);
        }
        matching::sort(candidates);
        Ok(())
    }

    /// Alternative titles and runtime are not part of the search results.
    async fn rate_details(
        &self,
        candidates: &mut [Candidate],
        kind: Kind,
        query: &SearchQuery,
    ) -> Result<(), ProviderError> {
        for candidate in candidates.iter_mut().take(MAX_DETAILED) {
            let path = format!("/{}/{}", kind.path(), candidate.result.id.value);
            let details: RatingDetails =
                match self.http.get(&path, &[("append_to_response", "alternative_titles")]).await {
                    Err(ProviderError::NotFound) => continue,
                    details => details?,
                };
            candidate.alternative_titles =
                details.alternative_titles.titles.into_iter().map(|alternative| alternative.title).collect();
            candidate.runtime_minutes =
                details.runtime.or(details.episode_run_time.first().copied()).filter(|minutes| *minutes > 0);
            candidate.rate(query);
        }
        matching::sort(candidates);
        Ok(())
    }

    pub(super) async fn lookup(
        &self,
        kind: Kind,
        id: &ExternalId,
        locale: &ScrapeLocale,
    ) -> Result<SearchResult, ProviderError> {
        let language = ("language", locale.language.as_str());
        let item = if id.provider == Provider::Tmdb {
            self.http.get(&format!("/{}/{}", kind.path(), number(id)?), &[language]).await?
        } else {
            self.find(kind, id, language).await?
        };
        Ok(SearchResult { score: 1.0, ..search_result(item) })
    }

    /// TMDB's own id for an id of any provider it knows.
    pub(super) async fn resolve(&self, kind: Kind, id: &ExternalId) -> Result<u64, ProviderError> {
        if id.provider == Provider::Tmdb {
            return number(id);
        }
        Ok(self.find(kind, id, ("language", "en")).await?.id)
    }

    async fn find(&self, kind: Kind, id: &ExternalId, language: (&str, &str)) -> Result<Item, ProviderError> {
        let source = match id.provider {
            Provider::Imdb => "imdb_id",
            Provider::Tvdb => "tvdb_id",
            Provider::Wikidata => "wikidata_id",
            _ => return Err(ProviderError::UnsupportedId),
        };
        // The id can come from a file, and it becomes part of the path.
        if id.value.is_empty() || !id.value.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Err(ProviderError::UnsupportedId);
        }
        let found: Found =
            self.http.get(&format!("/find/{}", id.value), &[("external_source", source), language]).await?;
        let results = match kind {
            Kind::Movie => found.movie_results,
            Kind::Show => found.tv_results,
            Kind::Set => return Err(ProviderError::UnsupportedId),
        };
        results.into_iter().next().ok_or(ProviderError::NotFound)
    }
}

fn number(id: &ExternalId) -> Result<u64, ProviderError> {
    id.value.trim().parse().map_err(|_| ProviderError::UnsupportedId)
}

fn search_result(item: Item) -> SearchResult {
    let original_title = filled(item.original_title);
    SearchResult {
        id: tmdb_id(item.id),
        title: filled(item.title).or_else(|| original_title.clone()).unwrap_or_default(),
        original_title,
        year: year(date(item.release_date.as_deref())),
        overview: filled(item.overview),
        poster_url: item.poster_path.as_deref().map(images::poster_preview),
        score: 0.0,
        reasons: Vec::new(),
        music: None,
    }
}
