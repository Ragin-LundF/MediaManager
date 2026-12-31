//! Finds out which title an item is and takes over its metadata.
//!
//! Only a clear match is applied without asking. The others get a mark and wait with their candidates until the user picks
//! one with [`App::apply_match`].

mod fill;
mod identify;
mod lists;
mod meanwhile;
mod movies;
mod music;
mod outages;
mod ratings;
mod sets;
mod shows;
mod sources;
mod suggestions;
mod undo;

use std::collections::BTreeSet;
use std::sync::Arc;

use mm_domain::ids::{ItemRef, JobId, LibraryId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::{ExternalId, Provider, Rating};
use mm_domain::movies::{Movie, MovieSet};
use mm_domain::scraped::{ScrapedMovie, ScrapedMovieSet, ScrapedShow, SearchResult};
use mm_providers::{ProviderError, ScrapeLocale, SearchQuery};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

pub use music::music_match_seconds;
pub(crate) use music::{MusicSources, start as start_music, still_waiting as waiting_music};
pub(crate) use ratings::start as start_ratings;
pub(crate) use shows::{add_missing, add_seasons, find_episode};
pub(crate) use sources::{JobSources, Sources, Wanted};
pub(crate) use suggestions::Suggestions;
pub(crate) use undo::Matches;

use crate::app::Core;
use crate::artwork::{self, Order};
use crate::commands::{After, follow};
use crate::edit::Fields;
use crate::events::Events;
use crate::items::{Picked, Scope, Target, label_of, problem, targets};
use crate::jobs::{Connection, JobContext, Stop};
use crate::preview::with_files;
use crate::retry::{self, Task};
use crate::series::Series;
use crate::{App, AppEvent, Error, Files, Reply, trailers};
use identify::Match;
pub(crate) use meanwhile::Title;

/// The providers have a rate limit anyway; this only bridges the time an answer takes.
const THREADS: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScrapeOptions {
    /// Fields to leave as they are, besides the locked ones.
    pub skipped: BTreeSet<LockableField>,
    /// Also get the missing artwork the profile wants.
    pub artwork: bool,
    /// Leaves everything as it is that has a value already.
    pub only_empty: bool,
    /// What the user wants to call the album they picked, whatever the source calls it.
    pub title: Option<String>,
}

impl Default for ScrapeOptions {
    fn default() -> Self {
        Self { skipped: BTreeSet::new(), artwork: true, only_empty: false, title: None }
    }
}

impl ScrapeOptions {
    /// Only for movie sets: finds out which collections they are, and which movies those have. Goes with
    /// [`Files::AppOnly`].
    #[must_use]
    pub fn for_set_lists() -> Self {
        Self {
            skipped: [LockableField::Title, LockableField::Plot].into(),
            artwork: false,
            only_empty: true,
            title: None,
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
    /// episodes; for a season or episode alone only this part changes. An artwork job follows, if files may change.
    ///
    /// Albums and artists get a job that changes no files and goes on after a restart of the app; for an artist its albums
    /// without a match come first.
    ///
    /// With [`Files::Preview`] the sources are asked, but nothing changes; the preview is complete when the job is done.
    pub fn start_scrape(&self, library: LibraryId, items: Vec<ItemRef>, options: ScrapeOptions, files: Files) -> JobId {
        if music::is_music(&items) && !files.is_preview() {
            return music::start(&self.core, library, items, options);
        }
        start(&self.core, library, items, options, files, None)
    }

    /// Makes the movie, show, set, album or artist the title with this id, whatever it was before, and gets its metadata at once.
    /// Fails with [`Error::Locked`] when the whole item is locked. Gives what went wrong with files.
    pub fn apply_match(
        &self,
        item: ItemRef,
        id: ExternalId,
        options: ScrapeOptions,
        files: Files,
    ) -> Reply<Vec<ItemError>> {
        let shared = Arc::clone(&self.core);
        self.run(move |core| {
            let (library, is_locked) = identify::place(core, item)?;
            if is_locked {
                return Err(Error::Locked);
            }
            if music::is_music(&[item]) {
                return if files.is_preview() { Ok(()) } else { music::pick(core, item, &id, &options) }
                    .map(|()| Vec::new());
            }
            let scope = Scope::load(&core.store, library)?;
            let sources = Sources::new(core, &scope, item);
            let answer = files.answer(|| Answer::ask(core, &sources, item, &id, options.artwork))?;
            let applied = with_files(core, &files, item, |core| {
                let applied = answer.apply(core, &scope, &options)?.map_err(|code| match code {
                    ErrorCode::ChangedMeanwhile => Error::Locked,
                    _ => Error::NotFound,
                })?;
                if core.is_rehearsal() {
                    artwork::rehearse(core, &applied.orders);
                    trailers::rehearse(core, item)?;
                }
                Ok::<_, Error>(applied)
            });
            let Applied { problems, orders } = applied?.ok_or(Error::FilesChanged)?;
            if !files.is_preview() {
                core.events.send(AppEvent::ItemsChanged(library));
                artwork::start_found(&shared, library, orders);
                if !matches!(files, Files::AppOnly) {
                    trailers::start_found(&shared, library, vec![item])?;
                    follow(&shared, library, &[item], After::Match)?;
                }
                lists::after_pick(&shared, item, &scope, sources.locale().clone());
            }
            Ok(problems)
        })
    }

    /// Asks the provider whether it accepts the stored key, e.g. right after the user typed it.
    pub fn test_api_key(&self, provider: Provider) -> Reply<()> {
        self.run(move |core| {
            let key = core.secrets.get(&crate::settings::secret_name(&provider))?;
            let (key, services) = (key.as_deref(), &core.services);
            let id = ExternalId { provider: Provider::Imdb, value: "tt0133093".to_owned() };
            let locale = ScrapeLocale::new("en", &core.store.settings()?.scrape);
            let answer = core.jobs.runtime().block_on(async {
                if provider == Provider::Trakt {
                    services.trakt(key.ok_or(ProviderError::MissingKey)?)?.check().await
                } else if let Some(movies) = services.movies(&provider, key) {
                    movies.lookup_movie(&id, &locale).await.map(drop)
                } else if let Some(artwork) = services.artwork(&provider, key) {
                    artwork.movie_artwork(&[id], &locale).await.map(drop)
                } else if let Some(ratings) = services.ratings(&provider, key) {
                    ratings.ratings(&id.value).await.map(drop)
                } else if let Some(music) = services.music(&provider, key) {
                    let query = SearchQuery { title: "Nirvana".to_owned(), ..SearchQuery::default() };
                    music.search_artists(&query).await.map(drop)
                } else {
                    Err(ProviderError::MissingKey)
                }
            });
            match answer {
                // It took the key and looked.
                Err(ProviderError::NotFound) => Ok(()),
                answer => Ok(answer?),
            }
        })
    }
}

/// What a provider said about a picked title, and the item as it was when it was asked.
enum Answer {
    Movie(Box<(Movie, ScrapedMovie)>),
    Set(Box<(MovieSet, ScrapedMovieSet)>),
    Show(Box<(Series, ScrapedShow)>),
}

impl Answer {
    fn ask(core: &Core, sources: &Sources, item: ItemRef, id: &ExternalId, with_artwork: bool) -> crate::Result<Self> {
        let (store, runtime) = (&core.store, core.jobs.runtime());
        let fetch = |known: &[ExternalId]| -> crate::Result<Fetched> {
            let found = runtime.block_on(sources.main()?.fetch(id, sources.locale()))?;
            let known = if is_other_pick(known, found.ids()) { &[] } else { known };
            Ok(runtime.block_on(sources.complete(found, known, with_artwork)))
        };
        Ok(match item {
            ItemRef::Movie(movie) => {
                let asked = store.movie(movie)?.ok_or(Error::NotFound)?;
                let Fetched::Movie(scraped) = fetch(&asked.metadata.ids)? else { return Err(Error::NoMatch) };
                Self::Movie(Box::new((asked, *scraped)))
            }
            ItemRef::MovieSet(set) => {
                let asked = crate::sets::find(store, set)?.ok_or(Error::NotFound)?;
                let mut scraped = runtime.block_on(core.set_provider()?.movie_set(id, sources.locale()))?;
                if with_artwork {
                    runtime.block_on(sources.add_set_images(&mut scraped));
                }
                Self::Set(Box::new((asked, scraped)))
            }
            ItemRef::Show(show) => {
                let asked = Series::load(store, show)?.ok_or(Error::NotFound)?;
                let Fetched::Show(mut scraped) = fetch(&asked.show.metadata.ids)? else { return Err(Error::NoMatch) };
                let is_same = !is_other_pick(&asked.show.metadata.ids, &scraped.metadata.ids);
                if let Some(order) = asked.show.alternative.as_ref().filter(|_| is_same) {
                    runtime.block_on(sources.renumber(&mut scraped, order))?;
                }
                Self::Show(Box::new((asked, *scraped)))
            }
            _ => return Err(Error::NoMatch),
        })
    }

    fn apply(
        &self,
        core: &Core,
        scope: &Scope,
        options: &ScrapeOptions,
    ) -> mm_store::Result<std::result::Result<Applied, ErrorCode>> {
        match self {
            Self::Movie(answer) => movies::apply(core, scope, &answer.0, answer.1.clone(), options, true),
            Self::Set(answer) => sets::apply(core, &answer.0, answer.1.clone(), options, true),
            Self::Show(answer) => {
                let picked = Picked { show: true, ..Picked::default() };
                shows::apply(core, scope, &answer.0, &picked, answer.1.clone(), options, true)
            }
        }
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
    files: Files,
    failed: Option<Vec<ItemRef>>,
) -> JobId {
    let task = Task::Scrape(library, items.clone(), options.clone(), files.clone());
    let shared = Arc::clone(core);
    let id = core.jobs.start(JobKind::Scrape, Some(library), move |job| {
        let shared = shared.for_job(job);
        let members = retry::members(&items, failed.as_deref().unwrap_or_default());
        run(&shared, library, &retry::only(&shared.store, items, failed)?, &options, &files, job)?;
        if members.is_empty() { Ok(()) } else { sets::write_members(&shared, &members, &files, job) }
    });
    core.jobs.keep_task(id, task);
    id
}

fn run(
    core: &Arc<Core>,
    library: LibraryId,
    items: &[ItemRef],
    options: &ScrapeOptions,
    files: &Files,
    job: &JobContext,
) -> std::result::Result<(), Stop> {
    // Marks and new facts of a preview go to a copy that is thrown away.
    let copy = files.is_preview().then(|| without_effect(core)).transpose()?;
    let core = copy.as_ref().unwrap_or(core);
    let scope = Scope::load(&core.store, library)?;
    let targets = targets(&core.store, items)?;
    job.set_progress(0, u32::try_from(targets.len()).ok(), String::new);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(THREADS).build().map_err(|error| {
        tracing::error!(%error, "no threads for scraping");
        Stop::failed("", ErrorCode::Internal)
    })?;
    let sources = JobSources::new(core, &scope, &targets);
    let scrape = Scrape { core, scope: &scope, options, files, job, connection: Connection::new(job), sources };
    let orders = std::sync::Mutex::new(Vec::new());
    let matched = std::sync::Mutex::new(Vec::new());
    pool.install(|| {
        let result = targets.par_iter().try_for_each(|target| {
            job.check()?;
            let label = label_of(&core.store, target.item());
            let found = job.guard(&label, || scrape.item(target, &label));
            if let Some(applied) = found.transpose()?.flatten() {
                applied.problems.into_iter().for_each(|problem| job.report(problem));
                orders.lock().unwrap_or_else(std::sync::PoisonError::into_inner).extend(applied.orders);
                // Parts of a show have no trailer of their own.
                let is_whole = !matches!(target, Target::Show(_, picked) if !picked.show);
                matched.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((target.item(), is_whole));
                job.items_changed(library);
            }
            job.advance(|| label);
            Ok(())
        });
        // Also for the items done before a cancel or a failure.
        let orders = std::mem::take(&mut *orders.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        scrape.sources.problems().into_iter().for_each(|problem| job.report(problem));
        if files.is_preview() {
            return result;
        }
        artwork::start_found(core, library, orders);
        let matched = std::mem::take(&mut *matched.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        if !matches!(files, Files::AppOnly) {
            let whole = matched.iter().filter(|(_, is_whole)| *is_whole).map(|(item, _)| *item).collect();
            trailers::start_found(core, library, whole)?;
        }
        result.and_then(|()| scrape.lists(&targets.iter().map(Target::item).collect()))?;
        if !matches!(files, Files::AppOnly) {
            let matched: Vec<ItemRef> = matched.into_iter().map(|(item, _)| item).collect();
            follow(core, library, &matched, After::Match)?;
        }
        Ok(())
    })
}

fn without_effect(core: &Core) -> mm_store::Result<Arc<Core>> {
    let mut copy = core.copy()?;
    copy.events = Events::silent();
    copy.suggestions = Arc::default();
    copy.matches = Arc::default();
    Ok(Arc::new(copy))
}

struct Scrape<'a> {
    core: &'a Core,
    scope: &'a Scope,
    options: &'a ScrapeOptions,
    files: &'a Files,
    job: &'a JobContext,
    connection: Connection<'a>,
    sources: JobSources<'a>,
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
        let (scope, options) = (self.scope, self.options);
        self.apply(item, label, |core| match (target, &asked, &fetched) {
            (Target::Movie(_), Title::Movie(movie), Fetched::Movie(scraped)) => {
                movies::apply(core, scope, movie, (**scraped).clone(), options, false)
            }
            (Target::Show(_, picked), Title::Show(series), Fetched::Show(scraped)) => {
                shows::apply(core, scope, series, picked, (**scraped).clone(), options, false)
            }
            _ => Ok(Err(ErrorCode::Internal)),
        })
    }

    fn apply(
        &self,
        item: ItemRef,
        label: &str,
        work: impl Fn(&Core) -> mm_store::Result<std::result::Result<Applied, ErrorCode>>,
    ) -> std::result::Result<Option<Applied>, Stop> {
        let applied = if let Files::Preview(preview) = self.files {
            // On the one copy rehearsals take turns.
            let _turn = self.core.change_items();
            preview.look(self.core, item, |core| {
                let applied = work(core)?;
                if let Ok(applied) = &applied {
                    artwork::rehearse(core, &applied.orders);
                }
                mm_store::Result::Ok(applied)
            })?
        } else {
            with_files(self.core, self.files, item, work)?.unwrap_or(Err(ErrorCode::Changed))
        };
        Ok(applied.map_or_else(|code| self.refused(item, label, code), Some))
    }

    fn refused(&self, item: ItemRef, label: &str, code: ErrorCode) -> Option<Applied> {
        self.job.report(problem(item, label, code));
        None
    }

    fn fetch(&self, item: ItemRef, label: &str, asked: &Title) -> std::result::Result<Option<Fetched>, Stop> {
        let core = self.core;
        let (ids, query) = match asked {
            Title::Movie(movie) => (&movie.metadata.ids, identify::movie_query(movie)),
            Title::Show(series) => (&series.show.metadata.ids, identify::show_query(&series.show)),
            // They have a job of their own.
            Title::Album(_) | Title::Artist(_) => return Ok(None),
        };
        let sources = self.sources.of(item);
        let source = match sources.main() {
            Ok(source) => source,
            Err(error) => return self.failed(item, label, error).map(|()| None),
        };
        let find = || async {
            Ok(match source.find(ids, &query, sources.locale()).await? {
                Match::Found(found) => Match::Found(sources.complete(found, ids, self.options.artwork).await),
                unclear @ Match::Unclear(_) => unclear,
            })
        };
        match self.connection.ask(find, is_offline)? {
            Ok(Match::Found(fetched)) => self.in_order(item, label, asked, fetched),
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

    /// With the numbers of the order the show uses. Without them, the files would get the data of other episodes.
    fn in_order(
        &self,
        item: ItemRef,
        label: &str,
        asked: &Title,
        mut fetched: Fetched,
    ) -> std::result::Result<Option<Fetched>, Stop> {
        let (Title::Show(series), Fetched::Show(found)) = (asked, &mut fetched) else { return Ok(Some(fetched)) };
        let show = &series.show;
        let is_other = is_other_title(&show.metadata.ids, &found.metadata.ids);
        let Some(order) = show.alternative.as_ref().filter(|_| !is_other) else { return Ok(Some(fetched)) };
        let ask = || async {
            let mut numbered = (**found).clone();
            self.sources.of(item).renumber(&mut numbered, order).await.map(|()| numbered)
        };
        match self.connection.ask(ask, is_offline)? {
            Ok(numbered) => Ok(Some(Fetched::Show(Box::new(numbered)))),
            // Also without a key: other shows need no answer of this source.
            Err(error) => {
                self.job.report(problem(item, label, error.code()));
                Ok(None)
            }
        }
    }

    /// Without a key, the other items of its kind would fail too.
    fn failed(&self, item: ItemRef, label: &str, error: ProviderError) -> std::result::Result<(), Stop> {
        if matches!(error, ProviderError::MissingKey | ProviderError::RejectedKey) && !self.sources.has_other_main() {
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
        let (provider, sources) = (self.core.set_provider()?, self.sources.of(item));
        let find = || async {
            let mut found = sets::find(&*provider, &set, sources.locale()).await?;
            if let Some(found) = found.as_mut().filter(|_| self.options.artwork) {
                sources.add_set_images(found).await;
            }
            Ok(found)
        };
        match self.connection.ask(find, is_offline)? {
            Ok(Some(scraped)) => {
                self.apply(item, label, |core| sets::apply(core, &set, scraped.clone(), self.options, false))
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

pub(crate) enum Fetched {
    Movie(Box<ScrapedMovie>),
    Show(Box<ScrapedShow>),
}

impl Fetched {
    fn ids(&self) -> &[ExternalId] {
        match self {
            Self::Movie(movie) => &movie.metadata.ids,
            Self::Show(show) => &show.metadata.ids,
        }
    }

    fn ratings(&mut self) -> &mut Vec<Rating> {
        match self {
            Self::Movie(movie) => &mut movie.metadata.ratings,
            Self::Show(show) => &mut show.metadata.ratings,
        }
    }
}

/// The ids say it is another title than before.
pub(crate) fn is_other_title(before: &[ExternalId], now: &[ExternalId]) -> bool {
    now.iter().any(|new| before.iter().any(|old| old.provider == new.provider && old.value != new.value))
}

/// Like [`is_other_title`] for a title the user picked: with no id in common, nothing says that it is still the same.
fn is_other_pick(before: &[ExternalId], now: &[ExternalId]) -> bool {
    is_other_title(before, now) || !before.is_empty() && !before.iter().any(|id| now.contains(id))
}

/// Results worth showing.
fn best(mut results: Vec<SearchResult>) -> Vec<SearchResult> {
    results.truncate(10);
    results
}
