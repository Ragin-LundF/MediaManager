//! Asks the providers for images.

use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::ids::ItemRef;
use mm_domain::jobs::ErrorCode;
use mm_domain::movies::MovieSet;
use mm_domain::scraped::ScrapedMovieSet;
use mm_providers::{ArtworkTarget, ProviderError};

use super::{Order, for_movie, for_series, for_set};
use crate::app::Core;
use crate::items::{Scope, Target};
use crate::jobs::{Connection, Stop};
use crate::scrape::{Fetched, JobSources, Sources, Wanted};
use crate::series::Series;
use crate::{Error, Result, sets};

pub fn candidates(core: &Core, item: ItemRef) -> Result<Vec<ArtworkCandidate>> {
    let store = &core.store;
    let runtime = core.jobs.runtime();
    match item {
        ItemRef::Movie(id) => {
            let movie = store.movie(id)?.ok_or(Error::NotFound)?;
            let scope = Scope::load(store, movie.library_id)?;
            runtime.block_on(Sources::new(core, &scope, item).images(&movie.metadata.ids, ArtworkTarget::Show))
        }
        ItemRef::MovieSet(id) => {
            let set = sets::find(store, id)?.ok_or(Error::NotFound)?;
            let movie = set.movies.first().map(|movie| store.movie(*movie)).transpose()?.flatten();
            let scope = Scope::load(store, movie.ok_or(Error::NotFound)?.library_id)?;
            let sources = Sources::new(core, &scope, item);
            Ok(runtime.block_on(of_set(core, &sources, &set))?.artwork)
        }
        ItemRef::Show(_) | ItemRef::Season(_) | ItemRef::Episode(_) => {
            let show = store.show_of(item)?.ok_or(Error::NotFound)?;
            let series = Series::load(store, show)?.ok_or(Error::NotFound)?;
            let scope = Scope::load(store, series.show.library_id)?;
            let target = target(&series, item)?;
            runtime.block_on(Sources::new(core, &scope, item).images(&series.show.metadata.ids, target))
        }
    }
}

fn target(series: &Series, item: ItemRef) -> Result<ArtworkTarget> {
    match item {
        // Images are only known for the seasons of the usual order.
        ItemRef::Season(_) if series.show.alternative.is_some() => Err(Error::NoMatch),
        ItemRef::Season(id) => {
            let season = series.seasons.iter().find(|season| season.id == id).ok_or(Error::NotFound)?;
            Ok(ArtworkTarget::Season(season.number))
        }
        ItemRef::Episode(id) => {
            let episode = series.episodes.iter().find(|episode| episode.id == id).ok_or(Error::NotFound)?;
            // Providers count in the order of the first broadcast.
            let number = match series.show.alternative {
                Some(_) => episode.numbers.aired,
                None => episode.numbers.aired.or_else(|| series.number_of(episode)),
            };
            number.map(ArtworkTarget::Episode).ok_or(Error::NoMatch)
        }
        _ => Ok(ArtworkTarget::Show),
    }
}

async fn of_set(core: &Core, sources: &Sources, set: &MovieSet) -> Result<ScrapedMovieSet> {
    let provider = core.set_provider()?;
    let mut found = provider.movie_set(set.ids.first().ok_or(Error::NoMatch)?, sources.locale()).await?;
    sources.add_set_images(&mut found).await;
    Ok(found)
}

/// What to download for an item. The inner error concerns this item only.
pub fn orders(
    core: &Core,
    scope: &Scope,
    all_sources: &JobSources,
    target: &Target,
    kinds: Option<&[ArtworkKind]>,
    connection: &Connection,
) -> std::result::Result<std::result::Result<Vec<Order>, ErrorCode>, Stop> {
    let sources = all_sources.of(target.item());
    let answer = match target {
        Target::Movie(id) => {
            let Some(movie) = core.store.movie(*id)?.filter(|movie| movie.library_id == scope.library.id) else {
                return Ok(Err(ErrorCode::NotFound));
            };
            let found = connection.ask(|| sources.images(&movie.metadata.ids, ArtworkTarget::Show), is_offline)?;
            found.map(|candidates| for_movie(scope, &movie, &candidates, kinds, false))
        }
        Target::Set(id) => {
            let Some(set) = sets::find(&core.store, *id)? else { return Ok(Err(ErrorCode::NotFound)) };
            let scraped = connection.ask(|| of_set(core, sources, &set), is_offline)?;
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
            // Unlike a request for images, this one has those of all seasons and episodes.
            let wanted = Wanted::Artwork;
            match connection.ask(|| sources.all_of(&series.show.metadata.ids, wanted), is_offline)? {
                Ok(Fetched::Show(scraped)) => {
                    Ok(for_series(scope, &series, &series.resolve(picked), &scraped, kinds, false))
                }
                Ok(Fetched::Movie(_)) => Err(Error::NoMatch),
                Err(error) => Err(error),
            }
        }
    };
    match answer {
        Ok(orders) => Ok(Ok(orders)),
        Err(Error::NoMatch) => Ok(Err(ErrorCode::NoMatch)),
        // The other items would fail too.
        Err(Error::Provider(error))
            if error.code() == ErrorCode::Unauthorized && !sources.has_several() && !all_sources.has_other_main() =>
        {
            Err(error.into())
        }
        Err(Error::Provider(error)) => Ok(Err(error.code())),
        Err(_) => Ok(Err(ErrorCode::Internal)),
    }
}

fn is_offline(error: &Error) -> bool {
    matches!(error, Error::Provider(ProviderError::Offline))
}
