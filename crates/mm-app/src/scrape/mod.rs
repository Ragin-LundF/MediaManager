//! Finds out which title an item is and takes over its metadata.
//!
//! Only a clear match is applied without asking. The others get a mark and wait with their candidates until the user picks
//! one with [`App::apply_match`].

mod identify;
mod lists;
mod meanwhile;
mod movies;
mod sets;
mod shows;
mod suggestions;
mod undo;

use std::collections::BTreeSet;
use std::sync::Arc;

use mm_domain::ids::{ItemRef, JobId, LibraryId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::scraped::{ScrapedMovie, ScrapedShow, SearchResult};
use mm_providers::{ProviderError, ScrapeLocale};
use rayon::prelude::*;

pub(crate) use identify::Source;
pub(crate) use shows::find_episode;
pub(crate) use suggestions::Suggestions;
pub(crate) use undo::Matches;

use crate::app::Core;
use crate::artwork::{self, Order};
use crate::edit::Fields;
use crate::items::{Picked, Scope, Target, label_of, problem, targets};
use crate::jobs::{Connection, JobContext, Stop};
use crate::retry::{self, Task};
use crate::series::Series;
use crate::{App, AppEvent, Error, Reply};
use identify::Match;
use meanwhile::Title;

/// The providers have a rate limit anyway; this only bridges the time an answer takes.
const THREADS: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrapeOptions {
    /// Fields to leave as they are, besides the locked ones.
    pub skipped: BTreeSet<LockableField>,
    /// Also get the missing artwork the profile wants.
    pub artwork: bool,
    /// Leaves everything as it is that has a value already.
    pub only_empty: bool,
    /// Changes nothing but the database.
    pub without_files: bool,
}

impl Default for ScrapeOptions {
    fn default() -> Self {
        Self { skipped: BTreeSet::new(), artwork: true, only_empty: false, without_files: false }
    }
}

impl ScrapeOptions {
    /// Only for movie sets: finds out which collections they are, and which movies those have.
    #[must_use]
    pub fn for_set_lists() -> Self {
        Self {
            skipped: [LockableField::Title, LockableField::Plot].into(),
            artwork: false,
            only_empty: true,
            without_files: true,
        }
    }

    fn locks(&self, item: &LockedFields) -> LockedFields {
        LockedFields { all: item.all, fields: item.fields.union(&self.skipped).copied().collect() }
    }

    /// Runs `merge`, which takes over what a provider said, as these options want it.
    fn merge<T: Fields + Clone>(&self, metadata: &mut T, merge: impl FnOnce(&mut T)) {
        let old = self.only_empty.then(|| metadata.clone());
        merge(metadata);
        if let Some(old) = old {
            metadata.keep_filled(old);
        }
    }
}

impl App {
    /// Gets the metadata of items: by a known id, or by a search with a clear result. Items without one are reported as
    /// [`ErrorCode::NoMatch`] and marked with `AttentionFlag::NeedsReview`. A show is scraped with its seasons and
    /// episodes; for a season or episode alone only this part changes. An artwork job follows.
    pub fn start_scrape(&self, library: LibraryId, items: Vec<ItemRef>, options: ScrapeOptions) -> JobId {
        start(&self.core, library, items, options, None)
    }

    /// Makes the movie, show or set the title with this id, whatever it was before, and gets its metadata at once.
    /// Fails with [`Error::Locked`] when the whole item is locked. Gives what went wrong with files.
    pub fn apply_match(&self, item: ItemRef, id: ExternalId, options: ScrapeOptions) -> Reply<Vec<ItemError>> {
        let shared = Arc::clone(&self.core);
        self.run(move |core| {
            let runtime = core.jobs.runtime();
            let (library, is_locked) = identify::place(core, item)?;
            if is_locked {
                return Err(Error::Locked);
            }
            let scope = Scope::load(&core.store, library)?;
            let locale = ScrapeLocale::new(&scope.library.metadata_language, &scope.settings.scrape);
            let applied = match item {
                ItemRef::Movie(movie) => {
                    let asked = core.store.movie(movie)?.ok_or(Error::NotFound)?;
                    let provider = core.movie_provider(&scope.settings)?;
                    let scraped = runtime.block_on(provider.movie(&id, &locale))?;
                    movies::apply(core, &scope, &asked, scraped, &options, true)?
                }
                ItemRef::MovieSet(set) => {
                    let asked = crate::sets::find(&core.store, set)?.ok_or(Error::NotFound)?;
                    let provider = core.set_provider(&scope.settings)?;
                    let scraped = runtime.block_on(provider.movie_set(&id, &locale))?;
                    sets::apply(core, &asked, scraped, &options, true)?
                }
                ItemRef::Show(show) => {
                    let asked = Series::load(&core.store, show)?.ok_or(Error::NotFound)?;
                    let provider = core.show_provider(&scope.settings)?;
                    let scraped = runtime.block_on(provider.show(&id, &locale))?;
                    let picked = Picked { show: true, ..Picked::default() };
                    shows::apply(core, &scope, &asked, &picked, scraped, &options, true)?
                }
                ItemRef::Season(_) | ItemRef::Episode(_) => return Err(Error::NoMatch),
            };
            core.events.send(AppEvent::ItemsChanged(library));
            let Applied { problems, orders } = applied.map_err(|code| match code {
                ErrorCode::ChangedMeanwhile => Error::Locked,
                _ => Error::NotFound,
            })?;
            artwork::start_found(&shared, library, orders);
            lists::after_pick(&shared, item, &scope, locale);
            Ok(problems)
        })
    }

    /// Asks the provider whether it accepts the stored key, e.g. right after the user typed it.
    pub fn test_api_key(&self, provider: Provider) -> Reply<()> {
        self.run(move |core| {
            let key = core.secrets.get(&crate::settings::secret_name(&provider))?;
            let movies = core.services.movies(&provider, key.as_deref()).ok_or(ProviderError::MissingKey)?;
            let id = ExternalId { provider: Provider::Tmdb, value: "603".to_owned() };
            let locale = ScrapeLocale::new("en", &core.store.settings()?.scrape);
            core.jobs.runtime().block_on(movies.lookup_movie(&id, &locale))?;
            Ok(())
        })
    }
}

/// What is left to do after an item has its new metadata.
#[derive(Debug, Default)]
struct Applied {
    problems: Vec<ItemError>,
    orders: Vec<Order>,
}

/// `failed`: only those of `items` that had problems.
pub(crate) fn start(
    core: &Arc<Core>,
    library: LibraryId,
    items: Vec<ItemRef>,
    options: ScrapeOptions,
    failed: Option<Vec<ItemRef>>,
) -> JobId {
    let task = Task::Scrape(library, items.clone(), options.clone());
    let shared = Arc::clone(core);
    let id = core.jobs.start(JobKind::Scrape, Some(library), move |job| {
        run(&shared, library, &retry::only(&shared.store, items, failed)?, &options, job)
    });
    core.jobs.keep_task(id, task);
    id
}

fn run(
    core: &Arc<Core>,
    library: LibraryId,
    items: &[ItemRef],
    options: &ScrapeOptions,
    job: &JobContext,
) -> std::result::Result<(), Stop> {
    let scope = Scope::load(&core.store, library)?;
    let targets = targets(&core.store, items)?;
    job.set_progress(0, u32::try_from(targets.len()).ok(), String::new);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(THREADS).build().map_err(|error| {
        tracing::error!(%error, "no threads for scraping");
        Stop::failed("", ErrorCode::Internal)
    })?;
    let scrape = Scrape { core, scope: &scope, options, job, connection: Connection::new(job) };
    let orders = std::sync::Mutex::new(Vec::new());
    pool.install(|| {
        let result = targets.par_iter().try_for_each(|target| {
            job.check()?;
            let label = label_of(&core.store, target.item());
            let found = job.guard(&label, || scrape.item(target, &label));
            if let Some(applied) = found.transpose()?.flatten() {
                applied.problems.into_iter().for_each(|problem| job.report(problem));
                orders.lock().unwrap_or_else(std::sync::PoisonError::into_inner).extend(applied.orders);
                job.items_changed(library);
            }
            job.advance(|| label);
            Ok(())
        });
        // Also for the items done before a cancel or a failure.
        let orders = std::mem::take(&mut *orders.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        artwork::start_found(core, library, orders);
        result.and_then(|()| scrape.lists(&targets.iter().map(Target::item).collect()))
    })
}

struct Scrape<'a> {
    core: &'a Core,
    scope: &'a Scope,
    options: &'a ScrapeOptions,
    job: &'a JobContext,
    connection: Connection<'a>,
}

impl Scrape<'_> {
    /// `None` when nothing changed; the reason is reported.
    fn item(&self, target: &Target, label: &str) -> std::result::Result<Option<Applied>, Stop> {
        let core = self.core;
        let item = target.item();
        if let Target::Set(id) = target {
            return self.set(*id, label);
        }
        let asked = Title::load(&core.store, item)?.filter(|title| title.library() == self.scope.library.id);
        let Some(asked) = asked else { return Ok(self.refused(item, label, ErrorCode::NotFound)) };
        if asked.locked().all {
            return Ok(None);
        }
        let Some(fetched) = self.fetch(item, label, &asked)? else { return Ok(None) };
        let applied = match (target, &asked, fetched) {
            (Target::Movie(_), Title::Movie(movie), Fetched::Movie(scraped)) => {
                movies::apply(core, self.scope, movie, *scraped, self.options, false)?
            }
            (Target::Show(_, picked), Title::Show(series), Fetched::Show(scraped)) => {
                shows::apply(core, self.scope, series, picked, *scraped, self.options, false)?
            }
            _ => Err(ErrorCode::Internal),
        };
        Ok(applied.map_or_else(|code| self.refused(item, label, code), Some))
    }

    fn locale(&self) -> ScrapeLocale {
        ScrapeLocale::new(&self.scope.library.metadata_language, &self.scope.settings.scrape)
    }

    fn refused(&self, item: ItemRef, label: &str, code: ErrorCode) -> Option<Applied> {
        self.job.report(problem(item, label, code));
        None
    }

    fn fetch(&self, item: ItemRef, label: &str, asked: &Title) -> std::result::Result<Option<Fetched>, Stop> {
        let core = self.core;
        let (source, ids, query) = match asked {
            Title::Movie(movie) => {
                let source = Source::Movies(core.movie_provider(&self.scope.settings)?);
                (source, &movie.metadata.ids, identify::movie_query(movie))
            }
            Title::Show(series) => {
                let source = Source::Shows(core.show_provider(&self.scope.settings)?);
                (source, &series.show.metadata.ids, identify::show_query(&series.show))
            }
        };
        let locale = self.locale();
        match self.connection.ask(|| source.find(ids, &query, &locale), is_offline)? {
            Ok(Match::Found(fetched)) => Ok(Some(fetched)),
            Ok(Match::Unclear(candidates)) => {
                let _changes = core.change_items();
                if Title::load(&core.store, item)?.is_none_or(|now| asked.is_outdated(&now)) {
                    self.job.report(problem(item, label, ErrorCode::ChangedMeanwhile));
                    return Ok(None);
                }
                core.suggestions.keep(item, query, candidates);
                identify::set_review(core, item, true)?;
                self.job.items_changed(self.scope.library.id);
                self.job.report(problem(item, label, ErrorCode::NoMatch));
                Ok(None)
            }
            Err(error) => self.failed(item, label, error).map(|()| None),
        }
    }

    /// Without a key, the other items would fail too.
    fn failed(&self, item: ItemRef, label: &str, error: ProviderError) -> std::result::Result<(), Stop> {
        if matches!(error, ProviderError::MissingKey | ProviderError::RejectedKey) {
            return Err(Stop::failed(label, error.code()));
        }
        self.job.report(problem(item, label, error.code()));
        Ok(())
    }

    fn set(&self, id: mm_domain::ids::MovieSetId, label: &str) -> std::result::Result<Option<Applied>, Stop> {
        let item = ItemRef::MovieSet(id);
        let Some(set) = crate::sets::find(&self.core.store, id)? else {
            return Ok(self.refused(item, label, ErrorCode::NotFound));
        };
        if set.locked.all {
            return Ok(None);
        }
        let provider = self.core.set_provider(&self.scope.settings)?;
        let locale = self.locale();
        match self.connection.ask(|| sets::find(&*provider, &set, &locale), is_offline)? {
            Ok(Some(scraped)) => {
                let applied = sets::apply(self.core, &set, scraped, self.options, false)?;
                Ok(applied.map_or_else(|code| self.refused(item, label, code), Some))
            }
            Ok(None) => {
                self.job.report(problem(item, label, ErrorCode::NoMatch));
                Ok(None)
            }
            Err(error) => self.failed(item, label, error).map(|()| None),
        }
    }
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "`Connection::ask` hands out references")]
fn is_offline(error: &ProviderError) -> bool {
    matches!(error, ProviderError::Offline)
}

enum Fetched {
    Movie(Box<ScrapedMovie>),
    Show(Box<ScrapedShow>),
}

/// The ids say it is another title than before.
pub(crate) fn is_other_title(before: &[ExternalId], now: &[ExternalId]) -> bool {
    now.iter().any(|new| before.iter().any(|old| old.provider == new.provider && old.value != new.value))
}

/// Results worth showing.
fn best(mut results: Vec<SearchResult>) -> Vec<SearchResult> {
    results.truncate(10);
    results
}
