//! New ratings for titles that are identified already. Nothing else about them changes.

use std::collections::HashMap;
use std::sync::Arc;

use mm_domain::ids::{ItemRef, JobId, LibraryId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::locks::LockableField;
use mm_domain::metadata::{ExternalId, Rating};
use mm_domain::movies::{Movie, MovieMetadata};
use mm_domain::scraped::ScrapedShow;
use mm_domain::tv::{Episode, EpisodeMetadata, ShowMetadata};
use mm_providers::ProviderError;
use rayon::prelude::*;

use super::sources::put_main_first;
use super::{Fetched, JobSources, THREADS, Title, Wanted, find_episode};
use crate::app::Core;
use crate::items::{Picked, Scope, Target, label_of, problem, targets};
use crate::jobs::{Connection, JobContext, Stop};
use crate::nfo::{NfoMode, save_movie};
use crate::preview::with_files;
use crate::retry::{self, Task};
use crate::series::Series;
use crate::{App, Error, Files};

impl App {
    /// Gets new ratings of movies, or of shows with their episodes, from all sources that know them, and writes the NFO
    /// files if the profile says so. Locked ratings stay. Titles without a known id are reported as
    /// [`ErrorCode::NoMatch`].
    pub fn start_rating_update(&self, library: LibraryId, items: Vec<ItemRef>, files: Files) -> JobId {
        start(&self.core, library, items, files, None)
    }
}

/// `failed`: only those of `items` that had problems.
pub(crate) fn start(
    core: &Arc<Core>,
    library: LibraryId,
    items: Vec<ItemRef>,
    files: Files,
    failed: Option<Vec<ItemRef>>,
) -> JobId {
    let task = Task::Ratings(library, items.clone(), files.clone());
    let shared = Arc::clone(core);
    let id = core.jobs.start(JobKind::Ratings, Some(library), move |job| {
        run(&shared.for_job(job), library, &retry::only(&shared.store, items, failed)?, &files, job)
    });
    core.jobs.keep_task(id, task);
    id
}

fn run(
    core: &Core,
    library: LibraryId,
    items: &[ItemRef],
    files: &Files,
    job: &JobContext,
) -> std::result::Result<(), Stop> {
    let scope = Scope::load(&core.store, library)?;
    let targets = targets(&core.store, items)?;
    let update = Update {
        core,
        scope: &scope,
        files,
        sources: JobSources::new(core, &scope, &targets),
        connection: Connection::new(job),
    };
    job.set_progress(0, u32::try_from(targets.len()).ok(), String::new);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(THREADS).build().map_err(|error| {
        tracing::error!(%error, "no threads for ratings");
        Stop::failed("", ErrorCode::Internal)
    })?;
    let result = pool.install(|| {
        targets.par_iter().try_for_each(|target| {
            job.check()?;
            let label = label_of(&core.store, target.item());
            match job.guard(&label, || update.item(target)).transpose()? {
                Some(Ok(Some(problems))) => {
                    for problem in problems {
                        job.report(problem);
                    }
                    job.items_changed(library);
                }
                Some(Err(reason)) => job.report(problem(target.item(), &label, reason)),
                Some(Ok(None)) | None => {}
            }
            job.advance(|| label);
            Ok(())
        })
    });
    update.sources.problems().into_iter().for_each(|problem| job.report(problem));
    result
}

struct Update<'a> {
    core: &'a Core,
    scope: &'a Scope,
    files: &'a Files,
    sources: JobSources<'a>,
    connection: Connection<'a>,
}

impl Update<'_> {
    /// `Ok(None)` when nothing changed. The inner error concerns this item only.
    fn item(
        &self,
        target: &Target,
    ) -> std::result::Result<std::result::Result<Option<Vec<ItemError>>, ErrorCode>, Stop> {
        let core = self.core;
        // Sets have no ratings, and those of albums come with the match.
        if matches!(target, Target::Set(_)) || target.is_music() {
            return Ok(Ok(None));
        }
        let asked = Title::load(&core.store, target.item())?.filter(|title| title.library() == self.scope.library.id);
        let Some(asked) = asked else { return Ok(Err(ErrorCode::NotFound)) };
        if asked.locked().all {
            return Ok(Ok(None));
        }
        if matches!(&asked, Title::Movie(movie) if movie.locked.contains(LockableField::Ratings)) {
            return Ok(Ok(None));
        }
        let ids = match &asked {
            Title::Movie(movie) => &movie.metadata.ids,
            Title::Show(series) => &series.show.metadata.ids,
            Title::Album(_) | Title::Artist(_) => return Ok(Ok(None)),
        };
        let found = match self.ask(target.item(), ids)? {
            Ok(found) => found,
            Err(reason) => return Ok(Err(reason)),
        };
        let saved = with_files(core, self.files, target.item(), |core| self.save(core, target, &asked, &found))?;
        Ok(saved.unwrap_or(Err(ErrorCode::Changed)))
    }

    fn save(
        &self,
        core: &Core,
        target: &Target,
        asked: &Title,
        found: &Fetched,
    ) -> mm_store::Result<std::result::Result<Option<Vec<ItemError>>, ErrorCode>> {
        let now = Title::load(&core.store, target.item())?.filter(|now| !asked.is_outdated(now));
        let problems = match (now, asked, target, found) {
            (Some(Title::Movie(movie)), Title::Movie(asked), _, Fetched::Movie(found)) => {
                self.movie(core, asked, *movie, found.metadata.ratings.clone())?
            }
            (Some(Title::Show(series)), Title::Show(asked), Target::Show(_, picked), Fetched::Show(found)) => {
                self.show(core, asked, &series, picked, (**found).clone())?
            }
            _ => return Ok(Err(ErrorCode::ChangedMeanwhile)),
        };
        Ok(Ok(problems))
    }

    fn ask(
        &self,
        item: ItemRef,
        ids: &[ExternalId],
    ) -> std::result::Result<std::result::Result<Fetched, ErrorCode>, Stop> {
        let is_offline = |error: &Error| matches!(error, Error::Provider(ProviderError::Offline));
        let sources = self.sources.of(item);
        let has_others = sources.has_several() || self.sources.has_other_main();
        match self.connection.ask(|| sources.all_of(ids, Wanted::Ratings), is_offline)? {
            Ok(found) => Ok(Ok(found)),
            // The other items would fail too.
            Err(Error::Provider(error)) if error.code() == ErrorCode::Unauthorized && !has_others => Err(error.into()),
            Err(Error::Provider(error)) => Ok(Err(error.code())),
            Err(_) => Ok(Err(ErrorCode::NoMatch)),
        }
    }

    /// `asked` is the movie as it was when the sources were asked: a rating the user changed since stays.
    fn movie(
        &self,
        core: &Core,
        asked: &Movie,
        mut movie: Movie,
        ratings: Vec<Rating>,
    ) -> mm_store::Result<Option<Vec<ItemError>>> {
        if movie.metadata.ratings != asked.metadata.ratings {
            return Ok(None);
        }
        let old = movie.metadata.ratings.clone();
        movie.metadata.merge(MovieMetadata { ratings, ..MovieMetadata::default() }, &movie.locked);
        put_main_first(&mut movie.metadata.ratings, &self.scope.settings.scrape, &movie.locked);
        if movie.metadata.ratings == old {
            return Ok(None);
        }
        save_movie(core, self.scope, movie, NfoMode::Auto).map(Some)
    }

    /// Like [`Self::movie`].
    fn show(
        &self,
        core: &Core,
        asked: &Series,
        before: &Series,
        picked: &Picked,
        found: ScrapedShow,
    ) -> mm_store::Result<Option<Vec<ItemError>>> {
        let mut series = before.clone();
        if picked.show && before.show.metadata.ratings == asked.show.metadata.ratings {
            let show = &mut series.show;
            let ratings = found.metadata.ratings;
            show.metadata.merge(ShowMetadata { ratings, ..ShowMetadata::default() }, &show.locked);
            put_main_first(&mut show.metadata.ratings, &self.scope.settings.scrape, &show.locked);
        }
        let episodes = series.resolve(picked).episodes;
        let asked: HashMap<_, _> = asked.episodes.iter().map(|old| (old.id, &old.metadata.ratings)).collect();
        let is_unchanged = |episode: &Episode| asked.get(&episode.id) == Some(&&episode.metadata.ratings);
        let picked = |episode: &&mut Episode| episodes.contains(&episode.id) && is_unchanged(episode);
        for episode in series.episodes.iter_mut().filter(picked) {
            if let Some(position) = find_episode(episode, before.show.order, &found.episodes) {
                let ratings = found.episodes[position].metadata.ratings.clone();
                let new = EpisodeMetadata { ratings, ..EpisodeMetadata::default() };
                episode.metadata.merge(new, &episode.locked);
            }
        }
        if series == *before {
            return Ok(None);
        }
        series.save(core, self.scope, Some(before), NfoMode::Auto, &Picked::default()).map(Some)
    }
}
