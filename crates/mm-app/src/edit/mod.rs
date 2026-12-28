//! Saves what the user edited. `before` is what the edit page showed: only what differs from it is stored, so a scan or
//! scrape that ran meanwhile does not get lost.

mod fields;

use std::collections::BTreeSet;

use mm_domain::ids::{LibraryId, ShowId};
use mm_domain::jobs::ItemError;
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::UserState;
use mm_domain::movies::Movie;
use mm_domain::tv::{Episode, Season, Show};

pub(crate) use fields::Fields;

use crate::app::Core;
use crate::items::{Picked, Scope};
use crate::nfo::{NfoMode, save_movie};
use crate::series::Series;
use crate::sets::Sets;
use crate::{App, AppEvent, Error, Reply, Result};

/// An item after saving.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved<T> {
    pub item: T,
    /// Files that could not be written. The item itself is stored.
    pub problems: Vec<ItemError>,
}

/// Copies the listed fields that the user changed.
macro_rules! take_changes {
    ($current:expr, $before:expr, $after:expr; $($field:ident).+ $(, $($more:ident).+)*) => {
        if $before.$($field).+ != $after.$($field).+ {
            $current.$($field).+ = $after.$($field).+.clone();
        }
        $(take_changes!($current, $before, $after; $($more).+);)*
    };
}

impl App {
    /// Stores the changed metadata, locks, user data, edition and source of a movie. Changed fields get locked unless
    /// the settings say otherwise. A changed set reference moves the movie to that set.
    ///
    /// Fails with [`Error::NoTitle`] or [`Error::NotFound`].
    pub fn save_movie(&self, before: Movie, after: Movie) -> Reply<Saved<Movie>> {
        self.run(move |core| {
            require_title(&after.metadata.title)?;
            let _changes = core.change_items();
            let mut movie = core.store.movie(before.id)?.ok_or(Error::NotFound)?;
            let scope = Scope::load(&core.store, movie.library_id)?;
            let changed = movie.metadata.take_changes(&before.metadata, &after.metadata);
            lock(&mut movie.locked, &before.locked, &after.locked, changed, &scope);
            take_user_changes(&mut movie.user, &before.user, &after.user);
            take_changes!(movie, before, after; edition, source);
            Sets::load(&core.store)?.link(&core.store, &mut movie)?;
            let problems = save_movie(core, &scope, movie, NfoMode::Auto)?;
            core.events.send(AppEvent::ItemsChanged(scope.library.id));
            Ok(Saved { item: core.store.movie(before.id)?.ok_or(Error::NotFound)?, problems })
        })
    }

    /// Stores the changed metadata, locks, episode order, rating and note of a show, like [`Self::save_movie`].
    pub fn save_show(&self, before: Show, after: Show) -> Reply<Saved<Show>> {
        self.run(move |core| {
            require_title(&after.metadata.title)?;
            let id = before.id;
            let (series, problems) = edit_series(core, id, |series, scope| {
                let show = &mut series.show;
                let changed = show.metadata.take_changes(&before.metadata, &after.metadata);
                lock(&mut show.locked, &before.locked, &after.locked, changed, scope);
                take_changes!(show, before, after; order, user_rating, note);
                Ok(())
            })?;
            Ok(Saved { item: series.show, problems })
        })
    }

    /// Stores the changed metadata and locks of a season, like [`Self::save_movie`].
    pub fn save_season(&self, before: Season, after: Season) -> Reply<Saved<Season>> {
        self.run(move |core| {
            let (id, show) = (before.id, before.show_id);
            let (series, problems) = edit_series(core, show, |series, scope| {
                let season = series.seasons.iter_mut().find(|season| season.id == id).ok_or(Error::NotFound)?;
                let changed = season.metadata.take_changes(&before.metadata, &after.metadata);
                lock(&mut season.locked, &before.locked, &after.locked, changed, scope);
                Ok(())
            })?;
            let item = series.seasons.into_iter().find(|season| season.id == id).ok_or(Error::NotFound)?;
            Ok(Saved { item, problems })
        })
    }

    /// Stores the changed metadata, locks, numbers, user data and source of an episode, like [`Self::save_movie`].
    pub fn save_episode(&self, before: Episode, after: Episode) -> Reply<Saved<Episode>> {
        self.run(move |core| {
            let (id, show) = (before.id, before.show_id);
            let (series, problems) = edit_series(core, show, |series, scope| {
                let episode = series.episodes.iter_mut().find(|episode| episode.id == id).ok_or(Error::NotFound)?;
                let changed = episode.metadata.take_changes(&before.metadata, &after.metadata);
                lock(&mut episode.locked, &before.locked, &after.locked, changed, scope);
                take_user_changes(&mut episode.user, &before.user, &after.user);
                take_changes!(episode, before, after; numbers, source);
                Ok(())
            })?;
            let item = series.episodes.into_iter().find(|episode| episode.id == id).ok_or(Error::NotFound)?;
            Ok(Saved { item, problems })
        })
    }
}

fn edit_series(
    core: &Core,
    id: ShowId,
    edit: impl FnOnce(&mut Series, &Scope) -> Result<()>,
) -> Result<(Series, Vec<ItemError>)> {
    let _changes = core.change_items();
    let before = Series::load(&core.store, id)?.ok_or(Error::NotFound)?;
    let library: LibraryId = before.show.library_id;
    let scope = Scope::load(&core.store, library)?;
    let mut series = before.clone();
    edit(&mut series, &scope)?;
    let problems = series.save(core, &scope, Some(&before), NfoMode::Auto, &Picked::default())?;
    core.events.send(AppEvent::ItemsChanged(library));
    Ok((Series::load(&core.store, id)?.ok_or(Error::NotFound)?, problems))
}

fn require_title(title: &str) -> Result<()> {
    if title.trim().is_empty() { Err(Error::NoTitle) } else { Ok(()) }
}

fn take_user_changes(user: &mut UserState, before: &UserState, after: &UserState) {
    take_changes!(user, before, after; watched, play_count, last_played, rating, note);
}

/// Locks the edited fields, except those the user unlocked in the same edit.
pub(crate) fn lock(
    locked: &mut LockedFields,
    before: &LockedFields,
    after: &LockedFields,
    changed: BTreeSet<LockableField>,
    scope: &Scope,
) {
    if before.all != after.all {
        locked.all = after.all;
    }
    if scope.settings.lock_edited_fields {
        locked.fields.extend(changed);
    }
    locked.fields.extend(after.fields.difference(&before.fields));
    locked.fields.retain(|field| after.fields.contains(field) || !before.fields.contains(field));
}
