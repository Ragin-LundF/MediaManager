//! Changes to many items at once.

mod change;
mod trash;
mod version;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use mm_domain::ids::{ItemRef, JobId, LibraryId, MovieSetId, Timestamp};
use mm_domain::jobs::{ErrorCode, JobKind};
use mm_domain::movies::SetReference;

use crate::app::Core;
use crate::items::{Picked, Scope, Target, label_of, problem, targets};
use crate::jobs::{JobContext, Stop};
use crate::marks::libraries_of;
use crate::nfo::{NfoMode, save_movie};
use crate::preview::{Outcome, with_files};
use crate::retry::Task;
use crate::series::Series;
use crate::sets;
use crate::{App, AppEvent, Files, ItemWork, Reply};
use change::{change_movie, change_series, keep_added};
pub(crate) use trash::trasher;
pub(crate) use version::{is_note, leads_to, markers_of, version_trasher};

/// What happens to all picked items. For seasons and shows, watched counts for the episodes below them.
#[derive(Debug, Clone, PartialEq)]
pub enum BulkChange {
    Watched(bool),
    /// 0 to 10; `None` removes the rating.
    Rating(Option<f32>),
    /// Upper and lower case count as the same, here and below. A word in another spelling gets this one.
    Add(WordList, Vec<String>),
    /// Not what the same job adds.
    Remove(WordList, Vec<String>),
    /// These words and no others.
    Replace(WordList, Vec<String>),
    /// Movies and shows. A new value keeps the country of the old one; `None` removes it.
    Certification(Option<String>),
    /// Protects items as a whole from scraping, or no longer.
    Lock(bool),
    /// Movies only.
    MovieSet(Option<MovieSetId>),
}

/// A list of words that a [`BulkChange`] edits. Episodes only have tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordList {
    Genres,
    Tags,
    Studios,
}

impl App {
    /// The studios of these movies and shows, each with the number of titles that have it.
    pub fn studios(&self, items: Vec<ItemRef>) -> Reply<Vec<(String, usize)>> {
        self.run(move |core| {
            let mut counts: BTreeMap<String, usize> = BTreeMap::new();
            for item in items {
                let studios = match item {
                    ItemRef::Movie(id) => core.store.movie(id)?.map(|movie| movie.metadata.studios),
                    ItemRef::Show(id) => core.store.show(id)?.map(|show| show.metadata.studios),
                    _ => None,
                };
                for studio in studios.into_iter().flatten().collect::<BTreeSet<_>>() {
                    *counts.entry(studio).or_default() += 1;
                }
            }
            Ok(counts.into_iter().collect())
        })
    }

    /// Changes many items and writes their NFO files if the profile says so.
    pub fn start_change(
        &self,
        library: LibraryId,
        items: Vec<ItemRef>,
        changes: Vec<BulkChange>,
        files: Files,
    ) -> JobId {
        self.start_work(JobKind::Change, library, items, ItemWork::Change(changes), files)
    }

    pub(crate) fn start_work(
        &self,
        kind: JobKind,
        library: LibraryId,
        items: Vec<ItemRef>,
        work: ItemWork,
        files: Files,
    ) -> JobId {
        let core = Arc::clone(&self.core);
        let task = Task::Work(library, items.clone(), work.clone());
        let id = self.core.jobs.start(kind, Some(library), move |job| {
            let core = core.for_job(job);
            let work = work.prepare(&core, library, &files)?;
            each(&core, &files, &targets(&core.store, &items)?, job, work)
        });
        self.core.jobs.keep_task(id, task);
        id
    }

    /// Forgets items; their files stay. A scan finds them again as long as the files are there.
    pub fn remove_items(&self, items: Vec<ItemRef>) -> Reply<()> {
        self.run(move |core| {
            let _changes = core.change_items();
            let libraries = libraries_of(core, &items)?;
            core.store.remove_items(&items)?;
            for library in libraries {
                core.events.send(AppEvent::ItemsChanged(library));
            }
            Ok(())
        })
    }
}

/// Works on one item after the other, while nobody else changes items.
pub(crate) fn each(
    core: &Core,
    files: &Files,
    targets: &[Target],
    job: &JobContext,
    work: impl Fn(&Core, &Target) -> Outcome,
) -> Result<(), Stop> {
    job.set_progress(0, u32::try_from(targets.len()).ok(), String::new);
    for target in targets {
        job.check()?;
        let label = label_of(&core.store, target.item());
        let result = job.guard(&label, || with_files(core, files, target.item(), |core| work(core, target)));
        match result.transpose()? {
            Some(Some(Some((library, problems)))) => {
                job.items_changed(library);
                for problem in problems {
                    job.report(problem);
                }
            }
            Some(Some(None)) => job.report(problem(target.item(), &label, ErrorCode::NotFound)),
            Some(None) => job.report(problem(target.item(), &label, ErrorCode::Changed)),
            // The panic is reported.
            None => {}
        }
        job.advance(|| label);
    }
    Ok(())
}

/// `at`: when items were watched.
pub(crate) fn changer(
    core: &Core,
    library: LibraryId,
    mut changes: Vec<BulkChange>,
    at: Timestamp,
) -> Result<impl Fn(&Core, &Target) -> Outcome + use<>, Stop> {
    keep_added(&mut changes);
    let scope = Scope::load(&core.store, library)?;
    let mut set = None;
    if let Some(id) = changes.iter().find_map(|change| if let BulkChange::MovieSet(id) = change { *id } else { None }) {
        let found = sets::find(&core.store, id)?.ok_or_else(|| Stop::failed("", ErrorCode::NotFound))?;
        set = Some(SetReference { name: found.name, plot: found.plot, ids: found.ids });
    }
    Ok(move |core: &Core, target: &Target| {
        let problems = match target {
            Target::Movie(id) => {
                let Some(mut movie) = core.store.movie(*id)?.filter(|movie| movie.library_id == library) else {
                    return Ok(None);
                };
                for change in &changes {
                    change_movie(&mut movie, change, set.as_ref(), scope.settings.lock_edited_fields, at);
                }
                save_movie(core, &scope, movie, NfoMode::Auto)?
            }
            Target::Show(id, picked) => {
                let Some(before) = Series::load(&core.store, *id)?.filter(|series| series.show.library_id == library)
                else {
                    return Ok(None);
                };
                let mut series = before.clone();
                for change in &changes {
                    change_series(&mut series, picked, change, scope.settings.lock_edited_fields, at);
                }
                series.save(core, &scope, Some(&before), NfoMode::Auto, &Picked::default())?
            }
            // shortcut: none of the changes is for music; add its words when somebody wants to edit many albums at once.
            Target::Album(_) | Target::Artist(_) => return Ok(None),
            Target::Set(id) => {
                let Some(mut set) = sets::find(&core.store, *id)? else { return Ok(None) };
                for change in &changes {
                    if let BulkChange::Lock(all) = change {
                        set.locked.all = *all;
                        core.store.save_movie_sets(std::slice::from_ref(&set))?;
                    }
                }
                sets::write_files(core, *id, NfoMode::Auto)?
            }
        };
        Ok(Some((library, problems)))
    })
}
