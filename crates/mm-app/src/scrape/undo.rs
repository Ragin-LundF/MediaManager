use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use mm_domain::ids::{EpisodeId, ItemRef};
use mm_domain::jobs::ItemError;
use mm_domain::locks::LockedFields;
use mm_domain::tv::{Episode, Season, SeasonMetadata};

use super::{Title, identify};
use crate::app::Core;
use crate::edit::Fields;
use crate::items::{self, Scope};
use crate::nfo::{NfoMode, save_movie};
use crate::series::Series;
use crate::sets::Sets;
use crate::{App, AppEvent, Error, Files, Reply, Result};

/// Titles before and after the user picked a match. Gone after a restart.
#[derive(Default)]
pub(crate) struct Matches(Mutex<HashMap<ItemRef, Picked>>);

#[derive(Clone)]
struct Picked {
    before: Title,
    after: Title,
    needed_review: bool,
}

impl Matches {
    /// To be called when the match is stored, but before the review mark goes. Only the last match of an item can be
    /// undone.
    pub fn remember(&self, core: &Core, item: ItemRef, before: Title) -> mm_store::Result<()> {
        if let Some(after) = Title::load(&core.store, item)? {
            let picked = Picked { before, after, needed_review: core.store.needs_review(item)? };
            self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(item, picked);
        }
        Ok(())
    }

    fn of(&self, item: ItemRef) -> Option<Picked> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).get(&item).cloned()
    }

    /// The last match cannot be undone any more.
    pub fn forget(&self, item: ItemRef) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&item);
    }
}

impl App {
    /// Takes back the last [`Self::apply_match`] of a movie, show, album or artist: metadata, ids and the review mark are as before, and
    /// NFO files are written again. What was changed after the match stays, and so do images that were downloaded. Gives
    /// what went wrong with files.
    ///
    /// Fails with [`Error::NotFound`] when there is nothing to take back.
    pub fn undo_match(&self, item: ItemRef, files: Files) -> Reply<Vec<ItemError>> {
        // A rehearsal has no matches of its own.
        let matches = Arc::clone(&self.core.matches);
        self.change(files, item, move |core| {
            let Picked { before, after, needed_review } = matches.of(item).ok_or(Error::NotFound)?;
            let library = before.library();
            let problems = match (before, after) {
                (Title::Movie(before), Title::Movie(after)) => {
                    let mut movie = core.store.movie(before.id)?.ok_or(Error::NotFound)?;
                    movie.metadata.put_back(before.metadata, &after.metadata);
                    Sets::load(&core.store)?.link(&core.store, &mut movie)?;
                    save_movie(core, &Scope::load(&core.store, library)?, movie, NfoMode::Auto)?
                }
                (Title::Show(before), Title::Show(after)) => restore(core, *before, &after)?,
                (Title::Album(before), Title::Album(after)) => {
                    let mut album = core.store.album(before.id)?.ok_or(Error::NotFound)?;
                    album.metadata.put_back(before.metadata, &after.metadata);
                    let tracks = core.store.tracks(album.id)?;
                    core.store.save_albums(&[(album, tracks)])?;
                    Vec::new()
                }
                (Title::Artist(before), Title::Artist(after)) => {
                    let mut artist = core.store.artist(before.id)?.ok_or(Error::NotFound)?;
                    artist.metadata.put_back(before.metadata, &after.metadata);
                    core.store.save_artists(&[artist])?;
                    Vec::new()
                }
                _ => return Err(Error::Internal),
            };
            identify::set_review(core, item, needed_review)?;
            if !core.is_rehearsal() {
                matches.forget(item);
            }
            core.events.send(AppEvent::ItemsChanged(library));
            Ok(problems)
        })
    }
}

fn restore(core: &Core, old: Series, after: &Series) -> Result<Vec<ItemError>> {
    let now = Series::load(&core.store, old.show.id)?.ok_or(Error::NotFound)?;
    let mut series = now.clone();
    if (series.show.order, &series.show.alternative) == (after.show.order, &after.show.alternative) {
        (series.show.order, series.show.alternative) = (old.show.order, old.show.alternative.clone());
    }
    series.show.metadata.put_back(old.show.metadata, &after.show.metadata);
    for season in &mut series.seasons {
        let before = old.seasons.iter().find(|old| old.id == season.id).map(|old| old.metadata.clone());
        if let Some(after) = after.seasons.iter().find(|after| after.id == season.id) {
            season.metadata.put_back(before.unwrap_or_default(), &after.metadata);
        }
    }
    let after: HashMap<EpisodeId, &Episode> = after.episodes.iter().map(|episode| (episode.id, episode)).collect();
    let mut old_episodes: HashMap<EpisodeId, Episode> =
        old.episodes.into_iter().map(|episode| (episode.id, episode)).collect();
    // What the match listed as missing goes, unless something was done with it.
    series.episodes.retain(|episode| {
        old_episodes.contains_key(&episode.id)
            || !episode.files.is_empty()
            || after.get(&episode.id).is_none_or(|after| *after != episode)
    });
    for episode in &mut series.episodes {
        if let Some((old, after)) = old_episodes.remove(&episode.id).zip(after.get(&episode.id)) {
            episode.metadata.put_back(old.metadata, &after.metadata);
            if episode.numbers == after.numbers {
                episode.numbers = old.numbers;
            }
        }
    }
    // What the match dropped had no files; it comes back.
    let dropped = old_episodes.into_values().filter(|episode| episode.files.is_empty());
    series.episodes.extend(dropped.map(|episode| Episode { id: EpisodeId::NEW, ..episode }));

    let kept = |id| series.episodes.iter().any(|episode| episode.id == id);
    let episodes = now.episodes.iter().map(|episode| episode.id).filter(|id| !kept(*id)).map(ItemRef::Episode);
    let is_new = |season: &&Season| {
        old.seasons.iter().all(|old| old.id != season.id)
            && season.files.is_empty()
            && season.metadata == SeasonMetadata::default()
            && season.locked == LockedFields::default()
    };
    let seasons: Vec<_> = series.seasons.iter().filter(is_new).map(|season| season.id).collect();
    let gone: Vec<ItemRef> = episodes.chain(seasons.iter().copied().map(ItemRef::Season)).collect();
    series.seasons.retain(|season| !seasons.contains(&season.id));
    core.store.remove_items(&gone)?;
    let scope = Scope::load(&core.store, now.show.library_id)?;
    Ok(series.save(core, &scope, Some(&now), NfoMode::Auto, &items::Picked::default())?)
}
