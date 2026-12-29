//! Renames files by the templates of the profile: a preview, then exactly this preview, with a journal for undo.

mod before;
mod check;
mod leftovers;
mod lists;
mod music;
mod names;
mod run;
mod unwanted;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use mm_domain::ids::{ItemRef, JobId, LibraryId, MovieId, RenameRunId};
use mm_domain::jobs::JobKind;
use mm_domain::library::LibraryKind;
use mm_domain::movies::{Movie, MovieSet};
use mm_domain::profile::RenameTemplates;
use mm_domain::rename::{JournaledOperation, RenameOperation, RenamePlan, RenameRun, RenameRunState};
use mm_naming::plan::{ExistingFiles, MovieToRename, ShowToRename, plan_movies, plan_shows};
use mm_store::Store;
use rayon::prelude::*;

pub(crate) use names::{WrongNames, refresh};
pub(crate) use run::folder_of;
pub(crate) use unwanted::{
    files_of as unwanted_files_of, has_link, is_disc_file, is_more_video, is_unwanted_name, patterns_of,
};

use crate::items::{Scope, Target, targets};
use crate::series::Series;
use crate::{App, Reply, Result};
use check::{Now, owners};

impl App {
    /// Shows what a rename would do; nothing on disk changes. Items with the right names are not in it. A show includes
    /// its seasons and episodes.
    pub fn preview_rename(&self, library: LibraryId, items: Vec<ItemRef>) -> Reply<RenamePlan> {
        self.run(move |core| {
            let scope = Scope::load(&core.store, library)?;
            preview(&core.store, &scope, items, false)
        })
    }

    /// Like [`Self::preview_rename`], but unwanted files stay where they are.
    pub fn preview_rename_without_trash(&self, library: LibraryId, items: Vec<ItemRef>) -> Reply<RenamePlan> {
        self.run(move |core| {
            let scope = Scope::load(&core.store, library)?;
            preview(&core.store, &scope, items, true)
        })
    }

    /// Runs a preview, without the items the user took out of it. It looks at everything again, and reports and leaves
    /// alone what has a conflict or is not as the preview saw it.
    pub fn start_rename(&self, library: LibraryId, plan: RenamePlan) -> JobId {
        let core = Arc::clone(&self.core);
        self.core
            .jobs
            .start(JobKind::Rename, Some(library), move |job| run::rename(&core.for_job(job), library, plan, job))
    }

    /// The rename history, newest first.
    pub fn rename_runs(&self) -> Reply<Vec<RenameRun>> {
        self.run(|core| Ok(core.store.rename_runs()?))
    }

    /// What a run of the history did or tried to do, in its order.
    pub fn rename_operations(&self, run: RenameRunId) -> Reply<Vec<JournaledOperation>> {
        self.run(move |core| Ok(core.store.rename_operations(run)?))
    }

    /// Renames that were cut off when the app ended the last time, newest first. An undo puts everything back; without
    /// it, a scan finds the files where they are now.
    pub fn interrupted_renames(&self) -> Reply<Vec<RenameRun>> {
        self.run(|core| {
            let mut runs = core.store.rename_runs()?;
            runs.retain(|run| run.state == RenameRunState::Open && core.interrupted_renames.contains(&run.id));
            Ok(runs)
        })
    }

    /// Leaves an interrupted rename as it is; it does not count as interrupted any more. It can still be undone.
    /// Gives the names of the files that are at none of them.
    pub fn keep_rename(&self, run: RenameRunId) -> Reply<Vec<String>> {
        self.run(
            move |core| {
                if core.interrupted_renames.contains(&run) { run::keep(core, run) } else { Ok(Vec::new()) }
            },
        )
    }

    /// Takes a rename back, as far as nothing else has the old names now.
    pub fn undo_rename(&self, run: RenameRunId) -> JobId {
        let core = Arc::clone(&self.core);
        self.core.jobs.start(JobKind::UndoRename, None, move |job| run::undo(&core.for_job(job), run, job))
    }
}

/// To be called before the first job: every open run was interrupted then.
pub(crate) fn open_runs(store: &Store) -> mm_store::Result<HashSet<RenameRunId>> {
    let runs = store.rename_runs()?.into_iter().filter(|run| run.state == RenameRunState::Open);
    Ok(runs.map(|run| run.id).collect())
}

fn preview(store: &Store, scope: &Scope, items: Vec<ItemRef>, keeps_unwanted: bool) -> Result<RenamePlan> {
    let targets = targets(store, &items)?;
    let mut plan = plan(store, scope, &targets, true)?;
    if !keeps_unwanted {
        unwanted::add(store, scope, &targets, &mut plan)?;
    }
    plan.items.par_iter_mut().try_for_each(|item| {
        item.stamp = Now::load(store, owners(item))?.map_or(0, |now| now.stamp);
        mm_store::Result::Ok(())
    })?;
    (plan.asked, plan.keeps_unwanted) = (items, keeps_unwanted);
    Ok(plan)
}

/// `asks_disk`: also counts lists of tracks that the library does not know.
fn plan(store: &Store, scope: &Scope, targets: &[Target], asks_disk: bool) -> Result<RenamePlan> {
    let library = scope.library.id;
    let known = store.known_files(library)?;
    let existing = || {
        let mut existing = ExistingFiles::default();
        known.iter().filter(|file| !file.missing).for_each(|file| existing.insert(file.root_id, &file.path));
        existing
    };
    let mut plan = RenamePlan::default();
    let templates = scope.library.rename_templates(&scope.settings);
    let movies = targets.par_iter().filter_map(|target| match target {
        Target::Movie(id) => store.movie(*id).transpose(),
        _ => None,
    });
    let mut movies = movies.collect::<mm_store::Result<Vec<Movie>>>()?;
    movies.retain(|movie| movie.library_id == library);
    if !movies.is_empty() {
        let sets = store.movie_sets()?;
        let places = places(&sets);
        let stays_beside_others = stays_beside_others(templates, scope.library.kind);
        let movies: Vec<_> = movies
            .iter()
            .map(|movie| MovieToRename { movie, set: places.get(&movie.id).copied(), stays_beside_others })
            .collect();
        plan = plan_movies(&movies, templates, existing())?;
    }

    if scope.library.kind == LibraryKind::Music {
        return music::plan(store, scope, targets, templates, existing(), asks_disk);
    }

    let shows = targets.par_iter().filter_map(|target| match target {
        Target::Show(id, picked) => {
            let series = Series::load(store, *id).transpose()?;
            Some(series.map(|mut series| {
                let wanted = series.resolve(picked);
                series.episodes.retain(|episode| wanted.episodes.contains(&episode.id));
                (series, picked.show)
            }))
        }
        _ => None,
    });
    let mut shows = shows.collect::<mm_store::Result<Vec<(Series, bool)>>>()?;
    shows.retain(|(series, _)| series.show.library_id == library);
    // Movies come first; the names they get are taken for shows.
    let taken: Vec<_> = plan
        .items
        .iter()
        .flat_map(|item| item.operations.iter().map(|operation| (item.root_id, operation)))
        .filter_map(|(root, operation)| match operation {
            RenameOperation::Move { to, .. } => Some((root, to.clone())),
            _ => None,
        })
        .collect();
    let existing = || {
        let mut existing = existing();
        for (root, path) in &taken {
            existing.insert(*root, path);
        }
        existing
    };
    // A few episodes do not take the folder of their show along.
    let without_folder = RenameTemplates { show_folder: String::new(), ..templates.clone() };
    // Whole shows can give the folders above them another case, so they come last.
    for (is_whole, templates) in [(false, &without_folder), (true, templates)] {
        let shows = shows.iter().filter(|(_, whole)| *whole == is_whole).map(|(series, _)| ShowToRename {
            show: &series.show,
            seasons: &series.seasons,
            episodes: &series.episodes,
        });
        let shows: Vec<_> = shows.collect();
        if !shows.is_empty() {
            let shows = plan_shows(&shows, templates, existing())?;
            plan.items.extend(shows.items);
        }
    }
    Ok(plan)
}

/// In a mixed library, a movie whose template names one folder stays among its neighbours, as shows do. More levels build
/// the whole path, or a second rename would nest them.
fn stays_beside_others(templates: &RenameTemplates, library: LibraryKind) -> bool {
    library == LibraryKind::Mixed && !["/", "parent"].iter().any(|levels| templates.movie_folder.contains(levels))
}

/// Name of the set and place in it, from 1.
fn places(sets: &[MovieSet]) -> HashMap<MovieId, (&str, Option<u32>)> {
    let places = sets.iter().flat_map(|set| {
        set.movies.iter().zip(1_u32..).map(|(movie, place)| (*movie, (set.name.as_str(), Some(place))))
    });
    places.collect()
}
