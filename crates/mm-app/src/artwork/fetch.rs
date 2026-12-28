//! Asks the providers for images.

use std::sync::Arc;

use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::ids::ItemRef;
use mm_domain::jobs::ErrorCode;
use mm_domain::metadata::ExternalId;
use mm_providers::{ArtworkTarget, MovieProvider, ProviderError, ScrapeLocale};

use super::{Order, for_movie, for_series, for_set};
use crate::app::Core;
use crate::items::{Scope, Target};
use crate::jobs::{Connection, Stop};
use crate::scrape::Source;
use crate::series::Series;
use crate::{Error, Result, sets};

pub fn candidates(core: &Core, item: ItemRef) -> Result<Vec<ArtworkCandidate>> {
    let store = &core.store;
    let runtime = core.jobs.runtime();
    match item {
        ItemRef::Movie(id) => {
            let movie = store.movie(id)?.ok_or(Error::NotFound)?;
            let scope = Scope::load(store, movie.library_id)?;
            let providers = core.movie_artwork_providers(&scope.settings);
            runtime.block_on(of_movie(&providers, &movie.metadata.ids, &locale(&scope)))
        }
        ItemRef::MovieSet(id) => {
            let set = sets::find(store, id)?.ok_or(Error::NotFound)?;
            let movie = set.movies.first().map(|movie| store.movie(*movie)).transpose()?.flatten();
            let scope = Scope::load(store, movie.ok_or(Error::NotFound)?.library_id)?;
            let provider = core.set_provider(&scope.settings)?;
            let id = set.ids.first().ok_or(Error::NoMatch)?;
            Ok(runtime.block_on(provider.movie_set(id, &locale(&scope)))?.artwork)
        }
        ItemRef::Show(_) | ItemRef::Season(_) | ItemRef::Episode(_) => {
            let show = store.show_of(item)?.ok_or(Error::NotFound)?;
            let series = Series::load(store, show)?.ok_or(Error::NotFound)?;
            let scope = Scope::load(store, series.show.library_id)?;
            let target = target(&series, item)?;
            let (ids, locale) = (&series.show.metadata.ids, locale(&scope));
            let mut found = Found::default();
            for provider in core.show_artwork_providers(&scope.settings) {
                found.add(runtime.block_on(async {
                    match Source::Shows(Arc::clone(&provider)).own_id(ids, &locale).await? {
                        Some(id) => provider.show_artwork(&id, target, &locale).await.map(Some),
                        None => Ok(None),
                    }
                }));
            }
            found.result()
        }
    }
}

fn target(series: &Series, item: ItemRef) -> Result<ArtworkTarget> {
    match item {
        ItemRef::Season(id) => {
            let season = series.seasons.iter().find(|season| season.id == id).ok_or(Error::NotFound)?;
            Ok(ArtworkTarget::Season(season.number))
        }
        ItemRef::Episode(id) => {
            let episode = series.episodes.iter().find(|episode| episode.id == id).ok_or(Error::NotFound)?;
            // Providers count in the order of the first broadcast.
            let number = episode.numbers.aired.or_else(|| series.number_of(episode));
            number.map(ArtworkTarget::Episode).ok_or(Error::NoMatch)
        }
        _ => Ok(ArtworkTarget::Show),
    }
}

fn locale(scope: &Scope) -> ScrapeLocale {
    ScrapeLocale::new(&scope.library.metadata_language, &scope.settings.scrape)
}

async fn of_movie(
    providers: &[Arc<dyn MovieProvider>],
    ids: &[ExternalId],
    locale: &ScrapeLocale,
) -> Result<Vec<ArtworkCandidate>> {
    let mut found = Found::default();
    for provider in providers {
        let answer = async {
            match Source::Movies(Arc::clone(provider)).own_id(ids, locale).await? {
                Some(id) => provider.movie_artwork(&id, locale).await.map(Some),
                None => Ok(None),
            }
        };
        found.add(answer.await);
    }
    found.result()
}

/// The answers of several providers. One that fails does not matter while another one knows the title.
#[derive(Default)]
struct Found {
    candidates: Option<Vec<ArtworkCandidate>>,
    error: Option<ProviderError>,
    was_asked: bool,
}

impl Found {
    /// `None`: the provider does not know the title.
    fn add(&mut self, answer: std::result::Result<Option<Vec<ArtworkCandidate>>, ProviderError>) {
        self.was_asked = true;
        match answer {
            Ok(Some(more)) => self.candidates.get_or_insert_default().extend(more),
            Ok(None) => {}
            Err(error) => _ = self.error.get_or_insert(error),
        }
    }

    fn result(self) -> Result<Vec<ArtworkCandidate>> {
        match (self.candidates, self.error) {
            (Some(candidates), _) => Ok(candidates),
            (None, Some(error)) => Err(error.into()),
            (None, None) if self.was_asked => Err(Error::NoMatch),
            (None, None) => Err(ProviderError::MissingKey.into()),
        }
    }
}

/// What to download for an item. The inner error concerns this item only.
pub fn orders(
    core: &Core,
    scope: &Scope,
    target: &Target,
    kinds: Option<&[ArtworkKind]>,
    connection: &Connection,
) -> std::result::Result<std::result::Result<Vec<Order>, ErrorCode>, Stop> {
    let locale = locale(scope);
    let answer = match target {
        Target::Movie(id) => {
            let Some(movie) = core.store.movie(*id)?.filter(|movie| movie.library_id == scope.library.id) else {
                return Ok(Err(ErrorCode::NotFound));
            };
            let providers = core.movie_artwork_providers(&scope.settings);
            let found = connection.ask(|| of_movie(&providers, &movie.metadata.ids, &locale), is_offline)?;
            found.map(|candidates| for_movie(scope, &movie, &candidates, kinds, false))
        }
        Target::Set(id) => {
            let Some(set) = sets::find(&core.store, *id)? else { return Ok(Err(ErrorCode::NotFound)) };
            let Some(id) = set.ids.first() else { return Ok(Err(ErrorCode::NoMatch)) };
            let provider = core.set_provider(&scope.settings)?;
            let scraped =
                connection.ask(|| async { provider.movie_set(id, &locale).await.map_err(Error::from) }, is_offline)?;
            match scraped {
                Ok(scraped) => Ok(for_set(core, &set, &scraped.artwork, kinds)?),
                Err(error) => Err(error),
            }
        }
        Target::Show(id, picked) => {
            let Some(series) =
                Series::load(&core.store, *id)?.filter(|series| series.show.library_id == scope.library.id)
            else {
                return Ok(Err(ErrorCode::NotFound));
            };
            // One request that has the images of all seasons and episodes.
            let provider = core.show_provider(&scope.settings)?;
            let ids = &series.show.metadata.ids;
            let ask = || async {
                match Source::Shows(Arc::clone(&provider)).own_id(ids, &locale).await? {
                    Some(id) => Ok(provider.show(&id, &locale).await?),
                    None => Err(Error::NoMatch),
                }
            };
            let scraped = connection.ask(ask, is_offline)?;
            match scraped {
                Ok(scraped) => Ok(for_series(scope, &series, &series.resolve(picked), &scraped, kinds, false)),
                Err(error) => Err(error),
            }
        }
    };
    match answer {
        Ok(orders) => Ok(Ok(orders)),
        Err(Error::NoMatch) => Ok(Err(ErrorCode::NoMatch)),
        // The other items would fail too.
        Err(Error::Provider(error @ (ProviderError::MissingKey | ProviderError::RejectedKey))) => Err(error.into()),
        Err(Error::Provider(error)) => Ok(Err(error.code())),
        Err(_) => Ok(Err(ErrorCode::Internal)),
    }
}

fn is_offline(error: &Error) -> bool {
    matches!(error, Error::Provider(ProviderError::Offline))
}
