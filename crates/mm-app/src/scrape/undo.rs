use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use mm_domain::ids::{EpisodeId, ItemRef};
use mm_domain::jobs::ItemError;
use mm_domain::movies::Movie;
use mm_domain::tv::{Episode, SeasonMetadata};

use super::identify;
use crate::app::Core;
use crate::items::{Picked, Scope};
use crate::nfo::{NfoMode, save_movie};
use crate::series::Series;
use crate::sets::Sets;
use crate::{App, AppEvent, Error, Reply, Result};

/// Movies and shows as they were before the user picked a match. Gone after a restart.
#[derive(Default)]
pub(crate) struct Matches(Mutex<HashMap<ItemRef, Before>>);

struct Before {
    title: Title,
    needs_review: bool,
}

enum Title {
    Movie(Box<Movie>),
    Show(Box<Series>),
}

impl Matches {
    /// Only the last match of an item can be undone.
    pub fn remember(&self, core: &Core, item: ItemRef) -> mm_store::Result<()> {
        let title = match item {
            ItemRef::Movie(id) => core.store.movie(id)?.map(|movie| Title::Movie(Box::new(movie))),
            ItemRef::Show(id) => Series::load(&core.store, id)?.map(|series| Title::Show(Box::new(series))),
            ItemRef::MovieSet(_) | ItemRef::Season(_) | ItemRef::Episode(_) => None,
        };
        if let Some(title) = title {
            let before = Before { title, needs_review: core.store.needs_review(item)? };
            self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(item, before);
        }
        Ok(())
    }

    fn take(&self, item: ItemRef) -> Option<Before> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&item)
    }
}

impl App {
    /// Takes back the last [`Self::apply_match`] of a movie or show: metadata, ids, locks and the review mark are as
    /// before, and NFO files are written again. Images that were downloaded stay. Gives what went wrong with files.
    ///
    /// Fails with [`Error::NotFound`] when there is nothing to take back.
    pub fn undo_match(&self, item: ItemRef) -> Reply<Vec<ItemError>> {
        self.run(move |core| {
            let Before { title, needs_review } = core.matches.take(item).ok_or(Error::NotFound)?;
            let _changes = core.change_items();
            let (library, problems) = match title {
                Title::Movie(before) => {
                    let mut movie = core.store.movie(before.id)?.ok_or(Error::NotFound)?;
                    let library = movie.library_id;
                    (movie.metadata, movie.locked) = (before.metadata, before.locked);
                    Sets::load(&core.store)?.link(&core.store, &mut movie)?;
                    (library, save_movie(core, &Scope::load(&core.store, library)?, movie, NfoMode::Auto)?)
                }
                Title::Show(before) => (before.show.library_id, restore(core, *before)?),
            };
            identify::set_review(core, item, needs_review)?;
            core.events.send(AppEvent::ItemsChanged(library));
            Ok(problems)
        })
    }
}

fn restore(core: &Core, old: Series) -> Result<Vec<ItemError>> {
    let now = Series::load(&core.store, old.show.id)?.ok_or(Error::NotFound)?;
    let mut series = now.clone();
    (series.show.metadata, series.show.locked) = (old.show.metadata, old.show.locked);
    for season in &mut series.seasons {
        match old.seasons.iter().find(|old| old.id == season.id) {
            Some(old) => (season.metadata, season.locked) = (old.metadata.clone(), old.locked.clone()),
            None => season.metadata = SeasonMetadata::default(),
        }
    }
    let mut old_episodes: HashMap<EpisodeId, Episode> =
        old.episodes.into_iter().map(|episode| (episode.id, episode)).collect();
    // What the match listed as missing goes.
    series.episodes.retain(|episode| old_episodes.contains_key(&episode.id) || !episode.files.is_empty());
    for episode in &mut series.episodes {
        if let Some(old) = old_episodes.remove(&episode.id) {
            (episode.metadata, episode.locked, episode.numbers) = (old.metadata, old.locked, old.numbers);
        }
    }
    // What the match dropped had no files; it comes back.
    let dropped = old_episodes.into_values().filter(|episode| episode.files.is_empty());
    series.episodes.extend(dropped.map(|episode| Episode { id: EpisodeId::NEW, ..episode }));

    let kept = |id| series.episodes.iter().any(|episode| episode.id == id);
    let episodes = now.episodes.iter().map(|episode| episode.id).filter(|id| !kept(*id)).map(ItemRef::Episode);
    let is_new =
        |season: &&mm_domain::tv::Season| season.files.is_empty() && old.seasons.iter().all(|old| old.id != season.id);
    let seasons: Vec<_> = now.seasons.iter().filter(is_new).map(|season| season.id).collect();
    let gone: Vec<ItemRef> = episodes.chain(seasons.iter().copied().map(ItemRef::Season)).collect();
    series.seasons.retain(|season| !seasons.contains(&season.id));
    core.store.remove_items(&gone)?;
    let scope = Scope::load(&core.store, now.show.library_id)?;
    Ok(series.save(core, &scope, Some(&now), NfoMode::Auto, &Picked::default())?)
}
