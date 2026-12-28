//! Another try for what a job had problems with.

use std::collections::HashSet;
use std::sync::Arc;

use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, JobId, LibraryId};
use mm_store::Store;

use crate::artwork::{self, Order};
use crate::scrape::{self, ScrapeOptions};
use crate::{App, scan};

/// What a job was asked to do.
#[derive(Clone)]
pub(crate) enum Task {
    Scan(LibraryId),
    Scrape(LibraryId, Vec<ItemRef>, ScrapeOptions),
    Artwork(LibraryId, Vec<ItemRef>, Option<Vec<ArtworkKind>>),
    /// The images that a scrape found.
    Orders(LibraryId, Arc<[Order]>),
}

impl App {
    /// Does the work of an ended job again, with the same options but only for the items it had problems with. `None`
    /// when the job is gone or of a kind that cannot be repeated like this.
    #[must_use]
    pub fn retry_job(&self, job: JobId) -> Option<JobId> {
        let core = &self.core;
        let (task, errors) = core.jobs.task(job)?;
        let failed: Vec<ItemRef> = errors.iter().filter_map(|error| error.item).collect();
        Some(match task {
            Task::Scan(library) => scan::start(core, library),
            Task::Scrape(library, items, options) => scrape::start(core, library, items, options, Some(failed)),
            Task::Artwork(library, items, kinds) => artwork::start(core, library, items, kinds, Some(failed)),
            Task::Orders(library, orders) => artwork::start_orders(core, library, orders, Some(failed)),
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
