use async_trait::async_trait;
use mm_domain::artwork::ArtworkCandidate;
use mm_domain::metadata::{Certification, ExternalId, PersonRole, Provider};
use mm_domain::movies::{MovieMetadata, SetReference};
use mm_domain::scraped::{ScrapedMovie, SearchResult};

use super::answers::{CountryReleases, Details, Images};
use super::search::Kind;
use super::texts::{Texts, certification, ids, ratings, trailers};
use super::{Tmdb, image_languages, images, people, tmdb_id};
use crate::error::ProviderError;
use crate::provider::{MovieProvider, ScrapeLocale, SearchQuery};
use crate::text::{date, filled, year};

const APPENDED: &str = "credits,external_ids,images,release_dates,translations,videos";
const THEATRICAL_RELEASE: u8 = 3;

#[async_trait]
impl MovieProvider for Tmdb {
    fn provider(&self) -> Provider {
        Provider::Tmdb
    }

    async fn search_movies(
        &self,
        query: &SearchQuery,
        locale: &ScrapeLocale,
    ) -> Result<Vec<SearchResult>, ProviderError> {
        self.search(Kind::Movie, query, locale).await
    }

    async fn lookup_movie(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<SearchResult, ProviderError> {
        self.lookup(Kind::Movie, id, locale).await
    }

    async fn movie(&self, id: &ExternalId, locale: &ScrapeLocale) -> Result<ScrapedMovie, ProviderError> {
        let id = self.resolve(Kind::Movie, id).await?;
        let languages = image_languages(locale);
        let query = [
            ("language", locale.language.as_str()),
            ("append_to_response", APPENDED),
            ("include_image_language", &languages),
            ("include_video_language", &languages),
        ];
        let details = self.http.get(&format!("/movie/{id}"), &query).await?;
        Ok(movie(details, locale))
    }

    async fn movie_artwork(
        &self,
        id: &ExternalId,
        locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError> {
        let id = self.resolve(Kind::Movie, id).await?;
        self.images(&format!("/movie/{id}/images"), locale).await
    }
}

impl Tmdb {
    pub(super) async fn images(
        &self,
        path: &str,
        locale: &ScrapeLocale,
    ) -> Result<Vec<ArtworkCandidate>, ProviderError> {
        let images: Images =
            self.http.get(path, &[("include_image_language", image_languages(locale).as_str())]).await?;
        Ok(images::candidates(images, None, None, locale))
    }
}

fn movie(mut details: Details, locale: &ScrapeLocale) -> ScrapedMovie {
    let texts = Texts::take(&mut details, locale);
    let release_date = date(details.release_date.as_deref());
    let country = &locale.certification_country;
    ScrapedMovie {
        artwork: images::candidates(
            details.images,
            details.poster_path.as_deref(),
            details.backdrop_path.as_deref(),
            locale,
        ),
        metadata: MovieMetadata {
            title: texts.title,
            original_title: texts.original_title,
            tagline: texts.tagline,
            plot: texts.overview,
            year: year(release_date),
            release_date,
            runtime_minutes: details.runtime.filter(|minutes| *minutes > 0),
            certification: movie_certification(details.release_dates.results, country),
            genres: details.genres.into_iter().map(|genre| genre.name).collect(),
            studios: details.production_companies.into_iter().map(|company| company.name).collect(),
            countries: details.production_countries.into_iter().map(|country| country.iso_3166_1).collect(),
            spoken_languages: details.spoken_languages.into_iter().map(|language| language.iso_639_1).collect(),
            ratings: ratings(details.vote_average, details.vote_count),
            ids: ids(details.id, details.external_ids),
            cast: people::cast(details.credits.cast, PersonRole::Actor),
            crew: people::crew(details.credits.crew),
            trailers: trailers(details.videos.results, locale),
            set: details
                .belongs_to_collection
                .and_then(|set| Some(SetReference { name: filled(set.name)?, plot: None, ids: vec![tmdb_id(set.id)] })),
            ..Default::default()
        },
    }
}

/// The one of the cinema release if there is any; discs can hold another cut.
fn movie_certification(countries: Vec<CountryReleases>, country: &str) -> Option<Certification> {
    let releases = countries.into_iter().find(|entry| entry.iso_3166_1 == country)?.release_dates;
    let rated = releases.into_iter().filter_map(|release| Some((release.kind, filled(release.certification)?)));
    let (_, value) = rated.min_by_key(|(kind, _)| *kind != THEATRICAL_RELEASE)?;
    Some(certification(country, &value))
}
