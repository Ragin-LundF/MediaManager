//! Finds out which title an item is and takes over its metadata.
//!
//! Only a clear match is applied without asking. The others get a mark and wait with their candidates until the user picks
//! one with [`App::apply_match`].

mod identify;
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
use crate::{App, AppEvent, Error, Reply};
use identify::Match;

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
}

impl Default for ScrapeOptions {
    fn default() -> Self {
        Self { skipped: BTreeSet::new(), artwork: true, only_empty: false }
    }
}

impl ScrapeOptions {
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
        let core = Arc::clone(&self.core);
        self.core.jobs.start(JobKind::Scrape, Some(library), move |job| run(&core, library, &items, &options, job))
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
                    let provider = core.movie_provider(&scope.settings)?;
                    let scraped = runtime.block_on(provider.movie(&id, &locale))?;
                    core.matches.remember(core, item)?;
                    movies::apply(core, &scope, movie, scraped, &options, true)?
                }
                ItemRef::MovieSet(set) => {
                    let provider = core.set_provider(&scope.settings)?;
                    let scraped = runtime.block_on(provider.movie_set(&id, &locale))?;
                    sets::apply(core, set, scraped, &options)?
                }
                ItemRef::Show(show) => {
                    let provider = core.show_provider(&scope.settings)?;
                    let scraped = runtime.block_on(provider.show(&id, &locale))?;
                    core.matches.remember(core, item)?;
                    let picked = Picked { show: true, ..Picked::default() };
                    shows::apply(core, &scope, show, &picked, scraped, &options, true)?
                }
                ItemRef::Season(_) | ItemRef::Episode(_) => return Err(Error::NoMatch),
            };
            core.events.send(AppEvent::ItemsChanged(library));
            let Applied { problems, orders } = applied.ok_or(Error::NotFound)?;
            artwork::start_orders(&shared, library, orders);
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
    let result = pool.install(|| {
        targets.par_iter().try_for_each(|target| {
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
        })
    });
    // Also for the items done before a cancel or a failure.
    artwork::start_orders(core, library, orders.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner));
    result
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
        let applied = match target {
            Target::Movie(id) => {
                let Some(movie) = core.store.movie(*id)?.filter(|movie| movie.library_id == self.scope.library.id)
                else {
                    return Ok(self.gone(item, label));
                };
                if movie.locked.all {
                    return Ok(None);
                }
                let source = Source::Movies(core.movie_provider(&self.scope.settings)?);
                let query = identify::movie_query(&movie);
                let Some(Fetched::Movie(scraped)) = self.fetch(item, label, &source, &movie.metadata.ids, query)?
                else {
                    return Ok(None);
                };
                movies::apply(core, self.scope, *id, *scraped, self.options, false)?
            }
            Target::Set(id) => return self.set(*id, label),
            Target::Show(id, picked) => {
                let Some(show) = core.store.show(*id)?.filter(|show| show.library_id == self.scope.library.id) else {
                    return Ok(self.gone(item, label));
                };
                let source = Source::Shows(core.show_provider(&self.scope.settings)?);
                let query = identify::show_query(&show);
                let Some(Fetched::Show(scraped)) = self.fetch(item, label, &source, &show.metadata.ids, query)? else {
                    return Ok(None);
                };
                shows::apply(core, self.scope, *id, picked, *scraped, self.options, false)?
            }
        };
        if applied.is_none() {
            return Ok(self.gone(item, label));
        }
        Ok(applied)
    }

    fn gone(&self, item: ItemRef, label: &str) -> Option<Applied> {
        self.job.report(problem(item, label, ErrorCode::NotFound));
        None
    }

    fn fetch(
        &self,
        item: ItemRef,
        label: &str,
        source: &Source,
        ids: &[ExternalId],
        query: mm_providers::SearchQuery,
    ) -> std::result::Result<Option<Fetched>, Stop> {
        let locale = ScrapeLocale::new(&self.scope.library.metadata_language, &self.scope.settings.scrape);
        match self.connection.ask(|| source.find(ids, &query, &locale), is_offline)? {
            Ok(Match::Found(fetched)) => Ok(Some(fetched)),
            Ok(Match::Unclear(candidates)) => {
                self.core.suggestions.keep(item, query, candidates);
                identify::set_review(self.core, item, true)?;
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
        let Some(set) = crate::sets::find(&self.core.store, id)? else { return Ok(self.gone(item, label)) };
        if set.locked.all {
            return Ok(None);
        }
        let provider = self.core.set_provider(&self.scope.settings)?;
        let locale = ScrapeLocale::new(&self.scope.library.metadata_language, &self.scope.settings.scrape);
        match self.connection.ask(|| sets::find(&*provider, &set, &locale), is_offline)? {
            Ok(Some(scraped)) => Ok(sets::apply(self.core, id, scraped, self.options)?),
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
