//! Changes to many items at once.

mod trash;

use std::sync::Arc;

use mm_domain::ids::{ItemRef, JobId, LibraryId, MovieSetId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::locks::LockableField;
use mm_domain::metadata::UserState;
use mm_domain::movies::SetReference;

use crate::app::{Core, now};
use crate::items::{Picked, Scope, Target, label_of, problem, targets};
use crate::jobs::{JobContext, Stop};
use crate::nfo::{NfoMode, save_movie};
use crate::series::Series;
use crate::sets;
use crate::{App, AppEvent, Reply};

/// What happens to all picked items. For seasons and shows, watched counts for the episodes below them.
#[derive(Debug, Clone, PartialEq)]
pub enum BulkChange {
    Watched(bool),
    /// 0 to 10; `None` removes the rating.
    Rating(Option<f32>),
    AddTags(Vec<String>),
    RemoveTags(Vec<String>),
    /// Protects items as a whole from scraping, or no longer.
    Lock(bool),
    /// Movies only.
    MovieSet(Option<MovieSetId>),
}

impl App {
    /// Changes many items and writes their NFO files if the profile says so.
    pub fn start_change(&self, library: LibraryId, items: Vec<ItemRef>, change: BulkChange) -> JobId {
        let core = Arc::clone(&self.core);
        self.core.jobs.start(JobKind::Change, Some(library), move |job| run(&core, library, &items, &change, job))
    }

    /// Forgets items; their files stay. A scan finds them again as long as the files are there.
    pub fn remove_items(&self, items: Vec<ItemRef>) -> Reply<()> {
        self.run(move |core| {
            let _changes = core.change_items();
            let mut libraries = Vec::new();
            for target in targets(&core.store, &items)? {
                let library = match target {
                    Target::Movie(id) => core.store.movie(id)?.map(|movie| movie.library_id),
                    Target::Show(id, _) => core.store.show(id)?.map(|show| show.library_id),
                    Target::Set(_) => None,
                };
                libraries.extend(library.filter(|library| !libraries.contains(library)));
            }
            core.store.remove_items(&items)?;
            for library in libraries {
                core.events.send(AppEvent::ItemsChanged(library));
            }
            Ok(())
        })
    }
}

/// Works on one item after the other, while nobody else changes items. `work` gives what went wrong with the files of an
/// item, or `None` when it is not in the library any more.
pub(crate) fn each(
    core: &Core,
    targets: &[Target],
    job: &JobContext,
    mut work: impl FnMut(&Target) -> Result<Option<Vec<ItemError>>, Stop>,
) -> Result<(), Stop> {
    job.set_progress(0, u32::try_from(targets.len()).ok(), String::new);
    for target in targets {
        job.check()?;
        let label = label_of(&core.store, target.item());
        let result = {
            let _changes = core.change_items();
            job.guard(&label, || work(target))
        };
        match result.transpose()?.flatten() {
            Some(problems) => problems.into_iter().for_each(|problem| job.report(problem)),
            None => job.report(problem(target.item(), &label, ErrorCode::NotFound)),
        }
        job.advance(|| label);
    }
    Ok(())
}

fn run(core: &Core, library: LibraryId, items: &[ItemRef], change: &BulkChange, job: &JobContext) -> Result<(), Stop> {
    let scope = Scope::load(&core.store, library)?;
    let set = match change {
        BulkChange::MovieSet(Some(id)) => {
            let set = sets::find(&core.store, *id)?.ok_or_else(|| Stop::failed("", ErrorCode::NotFound))?;
            Some(SetReference { name: set.name, plot: set.plot, ids: set.ids })
        }
        _ => None,
    };
    each(core, &targets(&core.store, items)?, job, |target| {
        let problems = match target {
            Target::Movie(id) => {
                let Some(mut movie) = core.store.movie(*id)?.filter(|movie| movie.library_id == library) else {
                    return Ok(None);
                };
                let locks_edits = scope.settings.lock_edited_fields;
                match change {
                    BulkChange::Watched(watched) => set_watched(&mut movie.user, *watched),
                    BulkChange::Rating(rating) => movie.user.rating = *rating,
                    BulkChange::AddTags(_) | BulkChange::RemoveTags(_) => {
                        if change_tags(&mut movie.metadata.tags, change) && locks_edits {
                            movie.locked.fields.insert(LockableField::Tags);
                        }
                    }
                    BulkChange::Lock(all) => movie.locked.all = *all,
                    BulkChange::MovieSet(id) => {
                        movie.metadata.set.clone_from(&set);
                        movie.set_id = *id;
                        if locks_edits {
                            movie.locked.fields.insert(LockableField::MovieSet);
                        }
                    }
                }
                save_movie(core, &scope, movie, NfoMode::Auto)?
            }
            Target::Show(id, picked) => {
                let Some(before) = Series::load(&core.store, *id)?.filter(|series| series.show.library_id == library)
                else {
                    return Ok(None);
                };
                let mut series = before.clone();
                change_series(&mut series, picked, change, scope.settings.lock_edited_fields);
                series.save(core, &scope, Some(&before), NfoMode::Auto, &Picked::default())?
            }
            Target::Set(id) => {
                let Some(mut set) = sets::find(&core.store, *id)? else { return Ok(None) };
                if let BulkChange::Lock(all) = change {
                    set.locked.all = *all;
                    core.store.save_movie_sets(std::slice::from_ref(&set))?;
                }
                sets::write_files(core, *id, NfoMode::Auto)?
            }
        };
        job.items_changed(library);
        Ok(Some(problems))
    })
}

fn change_series(series: &mut Series, picked: &Picked, change: &BulkChange, locks_edits: bool) {
    let with_episodes = series.resolve(picked);
    if picked.show {
        let show = &mut series.show;
        match change {
            BulkChange::Rating(rating) => show.user_rating = *rating,
            BulkChange::Lock(all) => show.locked.all = *all,
            _ => {
                if change_tags(&mut show.metadata.tags, change) && locks_edits {
                    show.locked.fields.insert(LockableField::Tags);
                }
            }
        }
    }
    if let BulkChange::Lock(all) = change {
        let seasons = series.seasons.iter_mut().filter(|season| picked.seasons.contains(&season.id));
        seasons.for_each(|season| season.locked.all = *all);
    }
    for episode in &mut series.episodes {
        if let BulkChange::Watched(watched) = change {
            if with_episodes.episodes.contains(&episode.id) && !episode.files.is_empty() {
                set_watched(&mut episode.user, *watched);
            }
        } else if picked.episodes.contains(&episode.id) {
            match change {
                BulkChange::Rating(rating) => episode.user.rating = *rating,
                BulkChange::Lock(all) => episode.locked.all = *all,
                _ => {
                    if change_tags(&mut episode.metadata.tags, change) && locks_edits {
                        episode.locked.fields.insert(LockableField::Tags);
                    }
                }
            }
        }
    }
}

fn set_watched(user: &mut UserState, watched: bool) {
    if user.watched == watched {
        return;
    }
    user.watched = watched;
    if watched {
        user.play_count = user.play_count.max(1);
        user.last_played = Some(now());
    } else {
        (user.play_count, user.last_played) = (0, None);
    }
}

/// Whether the tags are different now. Upper and lower case count as the same.
fn change_tags(tags: &mut Vec<String>, change: &BulkChange) -> bool {
    let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
    let old = tags.len();
    match change {
        BulkChange::AddTags(new) => {
            for tag in new.iter().map(|tag| tag.trim()).filter(|tag| !tag.is_empty()) {
                if !tags.iter().any(|known| same(known, tag)) {
                    tags.push(tag.to_owned());
                }
            }
        }
        BulkChange::RemoveTags(gone) => tags.retain(|tag| !gone.iter().any(|gone| same(gone, tag))),
        _ => {}
    }
    tags.len() != old
}
