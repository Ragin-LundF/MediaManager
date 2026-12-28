use mm_domain::ids::ItemRef;
use mm_domain::jobs::ErrorCode;
use mm_domain::locks::LockableField;
use mm_domain::movies::MovieSet;
use mm_domain::scraped::ScrapedMovieSet;
use mm_providers::{MovieSetProvider, ProviderError, ScrapeLocale, SearchQuery};

use super::{Applied, ScrapeOptions};
use crate::app::Core;
use crate::items::{Scope, Target, targets};
use crate::jobs::{JobContext, Stop};
use crate::nfo::{NfoMode, save_movie};
use crate::{Files, artwork, sets};

/// By id, or by the only result with the same name.
pub async fn find(
    provider: &dyn MovieSetProvider,
    set: &MovieSet,
    locale: &ScrapeLocale,
) -> std::result::Result<Option<ScrapedMovieSet>, ProviderError> {
    for id in &set.ids {
        match provider.movie_set(id, locale).await {
            Err(ProviderError::NotFound | ProviderError::UnsupportedId) => {}
            found => return found.map(Some),
        }
    }
    let query = SearchQuery { title: set.name.clone(), ..SearchQuery::default() };
    let results = provider.search_sets(&query, locale).await?;
    let name = set.name.trim().to_lowercase();
    let mut same = results.iter().filter(|result| result.title.trim().to_lowercase() == name);
    match (same.next(), same.next()) {
        (Some(result), None) => provider.movie_set(&result.id, locale).await.map(Some),
        _ => Ok(None),
    }
}

/// Takes over what the provider said, like [`super::movies::apply`].
pub fn apply(
    core: &Core,
    asked: &MovieSet,
    scraped: ScrapedMovieSet,
    options: &ScrapeOptions,
    is_picked: bool,
) -> mm_store::Result<Result<Applied, ErrorCode>> {
    let Some(mut set) = sets::find(&core.store, asked.id)? else { return Ok(Err(ErrorCode::NotFound)) };
    let is_other = || (&set.name, &set.ids, &set.locked) != (&asked.name, &asked.ids, &asked.locked);
    if set.locked.all || !is_picked && is_other() {
        return Ok(Err(ErrorCode::ChangedMeanwhile));
    }
    let locks = options.locks(&set.locked);
    // Other ids by now: a job matched another title meanwhile, and nothing of that belongs to the picked one.
    let asked = if is_picked && set.ids != asked.ids { &set.clone() } else { asked };
    let is_free = |is_empty: bool| is_empty || !options.only_empty;
    if is_free(set.name.is_empty())
        && set.name == asked.name
        && !locks.contains(LockableField::Title)
        && !scraped.name.trim().is_empty()
    {
        set.name = scraped.name;
    }
    if is_free(set.plot.is_none())
        && set.plot == asked.plot
        && !locks.contains(LockableField::Plot)
        && scraped.plot.is_some()
    {
        set.plot = scraped.plot;
    }
    let collection = scraped.ids.first().cloned();
    if is_free(set.ids.is_empty()) && !scraped.ids.is_empty() {
        set.ids = scraped.ids;
    }
    let artwork = scraped.artwork;
    let (set, problems) = sets::store(core, set)?;
    if let Some(collection) = collection {
        core.store.save_set_list(set.id, &collection, &scraped.movies)?;
    }
    let orders = if options.artwork && core.changes_files() {
        artwork::for_set(core, &set, &artwork, None)?
    } else {
        Vec::new()
    };
    Ok(Ok(Applied { problems, orders }))
}

/// Writes the files of movies that know their matched set already, but could not be written.
pub fn write_members(core: &Core, movies: &[ItemRef], files: &Files, job: &JobContext) -> Result<(), Stop> {
    crate::bulk::each(core, files, &targets(&core.store, movies)?, job, |core, target| {
        let Target::Movie(id) = target else { return Ok(None) };
        let Some(movie) = core.store.movie(*id)? else { return Ok(None) };
        let scope = Scope::load(&core.store, movie.library_id)?;
        Ok(Some((scope.library.id, save_movie(core, &scope, movie, NfoMode::Auto)?)))
    })
}
