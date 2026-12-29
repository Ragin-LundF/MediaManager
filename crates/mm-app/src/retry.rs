//! Another try for what a job had problems with.

use std::collections::HashSet;
use std::sync::Arc;

use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, JobId, LibraryId};
use mm_domain::jobs::ErrorCode;
use mm_store::Store;

use crate::artwork::{self, Order};
use crate::scrape::{self, ScrapeOptions};
use crate::{App, Files, ItemWork, scan, subtitles, trailers};

/// What a job was asked to do.
#[derive(Clone)]
pub(crate) enum Task {
    Scan(LibraryId),
    Scrape(LibraryId, Vec<ItemRef>, ScrapeOptions, Files),
    Music(LibraryId, Vec<ItemRef>, ScrapeOptions),
    Artwork(LibraryId, Vec<ItemRef>, Option<Vec<ArtworkKind>>),
    Ratings(LibraryId, Vec<ItemRef>, Files),
    Trailers(LibraryId, Vec<ItemRef>),
    Subtitles(LibraryId, Vec<ItemRef>),
    /// The images that a scrape found.
    Orders(LibraryId, Arc<[Order]>),
    Work(LibraryId, Vec<ItemRef>, ItemWork),
}

/// What another try of a job is about to do to files, for the question before it.
#[derive(Debug, Clone, PartialEq)]
pub enum Retry {
    /// It changes no file.
    Harmless,
    /// Matches this many items again.
    Match(LibraryId, usize),
    /// Updates the ratings of this many items.
    Ratings(LibraryId, usize),
    /// Gets images for this many items.
    Artwork {
        count: usize,
        /// Images of a former match go to the trash.
        replaces: bool,
    },
    /// Gets what this many items still lack, and replaces nothing.
    Trailers(usize),
    Subtitles(usize),
    /// Work on what was different from its preview. It needs a new one, so it is started like the first time and not
    /// with [`App::retry_job`].
    Work(LibraryId, Vec<ItemRef>, ItemWork),
}

impl App {
    /// `None` when the job is gone or cannot be repeated.
    #[must_use]
    pub fn retry_of(&self, job: JobId) -> Option<Retry> {
        let (task, errors) = self.core.jobs.task(job)?;
        let count = errors.iter().filter_map(|error| error.item).collect::<HashSet<_>>().len();
        Some(match task {
            Task::Scan(_)
            | Task::Music(..)
            | Task::Scrape(_, _, _, Files::AppOnly)
            | Task::Ratings(_, _, Files::AppOnly) => Retry::Harmless,
            Task::Scrape(library, ..) => Retry::Match(library, count),
            Task::Ratings(library, ..) => Retry::Ratings(library, count),
            Task::Artwork(..) => Retry::Artwork { count, replaces: false },
            Task::Trailers(..) => Retry::Trailers(count),
            Task::Subtitles(..) => Retry::Subtitles(count),
            Task::Orders(_, orders) => {
                let has_failed = |order: &Order| errors.iter().any(|error| error.item == Some(order.item()));
                Retry::Artwork { count, replaces: orders.iter().any(|order| order.replaces() && has_failed(order)) }
            }
            Task::Work(library, items, work) => {
                let changed = errors.iter().filter(|error| error.code == ErrorCode::Changed);
                let changed = changed.filter_map(|error| error.item).collect();
                let items = only(&self.core.store, items, Some(changed)).ok().filter(|items| !items.is_empty())?;
                Retry::Work(library, items, work)
            }
        })
    }

    /// Does the work of an ended job again, with the same options but only for the items it had problems with. `None`
    /// when the job is gone or of a kind that cannot be repeated like this. `files` counts for matching and ratings; a job that
    /// changed no files does not begin to.
    #[must_use]
    pub fn retry_job(&self, job: JobId, files: Files) -> Option<JobId> {
        let core = &self.core;
        let (task, errors) = core.jobs.task(job)?;
        let failed: Vec<ItemRef> = errors.iter().filter_map(|error| error.item).collect();
        Some(match task {
            Task::Scan(library) => scan::start_in(core, library, core.jobs.folders(job)),
            Task::Scrape(library, items, options, before) => {
                let files = if matches!(before, Files::AppOnly) { before } else { files };
                scrape::start(core, library, items, options, files, Some(failed))
            }
            Task::Music(library, items, options) => {
                let waiting = scrape::waiting_music(core, &items);
                let is_wanted = |item: &ItemRef| failed.contains(item) || waiting.contains(item);
                scrape::start_music(core, library, items.into_iter().filter(is_wanted).collect(), options)
            }
            Task::Artwork(library, items, kinds) => artwork::start(core, library, items, kinds, Some(failed)),
            Task::Trailers(library, items) => trailers::start(core, library, items, Some(failed)),
            Task::Subtitles(library, items) => subtitles::start(core, library, items, Some(failed)),
            Task::Ratings(library, items, before) => {
                let files = if matches!(before, Files::AppOnly) { before } else { files };
                scrape::start_ratings(core, library, items, files, Some(failed))
            }
            Task::Orders(library, orders) => artwork::start_orders(core, library, orders, Some(failed)),
            Task::Work(..) => return None,
        })
    }
}

/// Those of `items` that a problem was about. Problems of a show and of its parts count for all picked parts of it.
pub(crate) fn only(store: &Store, items: Vec<ItemRef>, failed: Option<Vec<ItemRef>>) -> mm_store::Result<Vec<ItemRef>> {
    let Some(failed) = failed else { return Ok(items) };
    let title = |item: ItemRef| -> mm_store::Result<ItemRef> {
        Ok(match item {
            ItemRef::Movie(_) | ItemRef::MovieSet(_) => item,
            _ => store.show_of(item)?.map_or(item, ItemRef::Show),
        })
    };
    let failed: HashSet<ItemRef> = failed.into_iter().map(title).collect::<mm_store::Result<_>>()?;
    let mut picked = Vec::new();
    for item in items {
        if failed.contains(&title(item)?) {
            picked.push(item);
        }
    }
    Ok(picked)
}

/// Movies a problem was about that are not among `items`: those of a matched set, whose files name it.
pub(crate) fn members(items: &[ItemRef], failed: &[ItemRef]) -> Vec<ItemRef> {
    let is_member = |item: &&ItemRef| matches!(item, ItemRef::Movie(_)) && !items.contains(item);
    failed.iter().filter(is_member).copied().collect()
}
