//! Saves what the user edited. `before` is what the edit page showed: only what differs from it is stored, so a scan or
//! scrape that ran meanwhile does not get lost.

mod assign;
mod fields;

use mm_domain::ids::{ItemRef, LibraryId, ShowId};
use mm_domain::jobs::ItemError;
use mm_domain::locks::LockedFields;
use mm_domain::metadata::UserState;
use mm_domain::movies::Movie;
use mm_domain::music::{Album, Artist};
use mm_domain::tv::{Episode, Season, Show};
use mm_scan::music::artist_key;

pub(crate) use fields::Fields;

use crate::app::Core;
use crate::items::{Picked, Scope};
use crate::nfo::{NfoMode, save_movie, save_music_album, save_music_artist};
use crate::series::Series;
use crate::sets::Sets;
use crate::{App, AppEvent, Error, Files, Reply, Result};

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
pub(crate) use take_changes;

impl App {
    /// Stores the changed metadata, locks, user data, edition and source of a movie. A changed set reference moves
    /// the movie to that set. `after.locked` decides about locks: the caller adds those of the changed fields if the
    /// settings say so, as only it knows which ones the user took away again.
    ///
    /// Fails with [`Error::NoTitle`], [`Error::NotFound`] or [`Error::FilesChanged`].
    pub fn save_movie(&self, before: Movie, after: Movie, files: Files) -> Reply<Saved<Movie>> {
        self.change(files, ItemRef::Movie(before.id), move |core| {
            require_title(&after.metadata.title)?;
            let mut movie = core.store.movie(before.id)?.ok_or(Error::NotFound)?;
            let scope = Scope::load(&core.store, movie.library_id)?;
            movie.metadata.take_changes(&before.metadata, &after.metadata);
            lock(&mut movie.locked, &before.locked, &after.locked);
            take_user_changes(&mut movie.user, &before.user, &after.user);
            take_changes!(movie, before, after; edition, source);
            Sets::load(&core.store)?.link(&core.store, &mut movie)?;
            let problems = save_movie(core, &scope, movie, NfoMode::Auto)?;
            core.events.send(AppEvent::ItemsChanged(scope.library.id));
            Ok(Saved { item: core.store.movie(before.id)?.ok_or(Error::NotFound)?, problems })
        })
    }

    /// Stores the changed metadata, locks, rating and note of a show, like [`Self::save_movie`].
    pub fn save_show(&self, before: Show, after: Show, files: Files) -> Reply<Saved<Show>> {
        self.change(files, ItemRef::Show(before.id), move |core| {
            require_title(&after.metadata.title)?;
            let id = before.id;
            let (series, problems) = edit_series(core, id, |series| {
                let show = &mut series.show;
                show.metadata.take_changes(&before.metadata, &after.metadata);
                lock(&mut show.locked, &before.locked, &after.locked);
                take_changes!(show, before, after; user_rating, note);
                Ok(())
            })?;
            Ok(Saved { item: series.show, problems })
        })
    }

    /// Stores the changed metadata and locks of a season, like [`Self::save_movie`].
    pub fn save_season(&self, before: Season, after: Season, files: Files) -> Reply<Saved<Season>> {
        self.change(files, ItemRef::Season(before.id), move |core| {
            let (id, show) = (before.id, before.show_id);
            let (series, problems) = edit_series(core, show, |series| {
                let season = series.seasons.iter_mut().find(|season| season.id == id).ok_or(Error::NotFound)?;
                season.metadata.take_changes(&before.metadata, &after.metadata);
                lock(&mut season.locked, &before.locked, &after.locked);
                Ok(())
            })?;
            let item = series.seasons.into_iter().find(|season| season.id == id).ok_or(Error::NotFound)?;
            Ok(Saved { item, problems })
        })
    }

    /// Stores the changed metadata, locks, numbers, user data and source of an episode, like [`Self::save_movie`].
    pub fn save_episode(&self, before: Episode, after: Episode, files: Files) -> Reply<Saved<Episode>> {
        self.change(files, ItemRef::Episode(before.id), move |core| {
            let (id, show) = (before.id, before.show_id);
            let (series, problems) = edit_series(core, show, |series| {
                let episode = series.episodes.iter_mut().find(|episode| episode.id == id).ok_or(Error::NotFound)?;
                episode.metadata.take_changes(&before.metadata, &after.metadata);
                lock(&mut episode.locked, &before.locked, &after.locked);
                take_user_changes(&mut episode.user, &before.user, &after.user);
                take_changes!(episode, before, after; numbers, source);
                Ok(())
            })?;
            let item = series.episodes.into_iter().find(|episode| episode.id == id).ok_or(Error::NotFound)?;
            Ok(Saved { item, problems })
        })
    }

    /// Stores the changed metadata and locks of an album, like [`Self::save_movie`].
    pub fn save_album(&self, before: Album, after: Album, files: Files) -> Reply<Saved<Album>> {
        self.change(files, ItemRef::Album(before.id), move |core| {
            require_title(&after.metadata.title)?;
            let id = before.id;
            let mut album = core.store.album(id)?.ok_or(Error::NotFound)?;
            album.metadata.take_changes(&before.metadata, &after.metadata);
            lock(&mut album.locked, &before.locked, &after.locked);
            let scope = Scope::load(&core.store, album.library_id)?;
            let problems = save_music_album(core, &scope, album, core.store.tracks(id)?, NfoMode::Auto)?;
            core.events.send(AppEvent::ItemsChanged(scope.library.id));
            Ok(Saved { item: core.store.album(id)?.ok_or(Error::NotFound)?, problems })
        })
    }

    /// Stores the changed metadata and locks of an artist, like [`Self::save_movie`]. Fails with
    /// [`Error::OtherArtist`] when the name is not just spelled differently.
    pub fn save_artist(&self, before: Artist, after: Artist, files: Files) -> Reply<Saved<Artist>> {
        self.change(files, ItemRef::Artist(before.id), move |core| {
            require_title(&after.metadata.name)?;
            let id = before.id;
            let mut artist = core.store.artist(id)?.ok_or(Error::NotFound)?;
            let key = artist_key(&artist.metadata.name);
            artist.metadata.take_changes(&before.metadata, &after.metadata);
            // With another name, the next scan would not find the artist again.
            if artist_key(&artist.metadata.name) != key {
                return Err(Error::OtherArtist);
            }
            lock(&mut artist.locked, &before.locked, &after.locked);
            let scope = Scope::load(&core.store, artist.library_id)?;
            let problems = save_music_artist(core, &scope, artist, NfoMode::Auto)?;
            core.events.send(AppEvent::ItemsChanged(scope.library.id));
            Ok(Saved { item: core.store.artist(id)?.ok_or(Error::NotFound)?, problems })
        })
    }
}

/// The caller holds `Core::change_items`.
fn edit_series(core: &Core, id: ShowId, edit: impl Fn(&mut Series) -> Result<()>) -> Result<(Series, Vec<ItemError>)> {
    let before = Series::load(&core.store, id)?.ok_or(Error::NotFound)?;
    let library: LibraryId = before.show.library_id;
    let scope = Scope::load(&core.store, library)?;
    let mut series = before.clone();
    edit(&mut series)?;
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

/// Takes over what the user locked and unlocked.
pub(crate) fn lock(locked: &mut LockedFields, before: &LockedFields, after: &LockedFields) {
    if before.all != after.all {
        locked.all = after.all;
    }
    locked.fields.extend(after.fields.difference(&before.fields));
    locked.fields.retain(|field| after.fields.contains(field) || !before.fields.contains(field));
}
