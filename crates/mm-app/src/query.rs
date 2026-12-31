//! Lists and details for the UI.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use mm_domain::ids::{AlbumId, ArtistId, EpisodeId, ItemRef, LibraryId, MediaFileId, MovieId, MovieSetId, ShowId};
use mm_domain::movies::{ListedMovie, Movie, MovieSet};
use mm_domain::music::{Album, Artist, Track};
use mm_domain::rows::{AlbumRow, ArtistRow, AttentionFlag, EpisodeRow, MovieRow, ShowRow};
use mm_domain::tv::{Episode, Season, Show};

use crate::app::Core;
use crate::damage::{damaged_episodes, damaged_movies};
use crate::rename::refresh;
use crate::{App, Reply, Result};

/// A show with everything below it.
#[derive(Debug, Clone, PartialEq)]
pub struct ShowDetail {
    pub show: Show,
    /// By number, specials first.
    pub seasons: Vec<Season>,
}

impl App {
    /// The movies of one library, or of all, in no particular order.
    ///
    /// `name_differs` is compared in the background; `AppEvent::ItemsChanged` follows when it turns out different.
    pub fn movies(&self, library: Option<LibraryId>) -> Reply<Vec<MovieRow>> {
        refresh(&self.core);
        self.run(move |core| {
            let wrong_names = core.wrong_names.items();
            let mut rows = core.store.movie_rows(library)?;
            let damaged = damaged_movies(core, library)?;
            for row in &mut rows {
                row.name_differs = wrong_names.contains(&(row.library_id, ItemRef::Movie(row.id)));
                if damaged.contains(&ItemRef::Movie(row.id)) && !row.hidden {
                    row.attention.push(AttentionFlag::DamagedVideo);
                }
            }
            let mut missing = core.store.movies_without_languages(library)?;
            for row in &mut rows {
                row.missing_languages = missing.remove(&row.id).unwrap_or_default();
            }
            let without_nfo = libraries_without_nfo(core)?;
            for row in rows.iter_mut().filter(|row| without_nfo.contains(&row.library_id)) {
                forget_missing_nfo(&mut row.attention);
            }
            Ok(rows)
        })
    }

    /// The shows of one library, or of all, in no particular order.
    ///
    /// `name_differs` is as in [`Self::movies`].
    pub fn shows(&self, library: Option<LibraryId>) -> Reply<Vec<ShowRow>> {
        refresh(&self.core);
        self.run(move |core| {
            let wrong_names = core.wrong_names.items();
            let mut rows = core.store.show_rows(library)?;
            let damaged: HashSet<ShowId> =
                damaged_episodes(core, library, None)?.into_iter().map(|(show, _)| show).collect();
            for row in &mut rows {
                row.name_differs = wrong_names.contains(&(row.library_id, ItemRef::Show(row.id)));
                if damaged.contains(&row.id) && !row.hidden {
                    row.attention.push(AttentionFlag::DamagedVideo);
                }
            }
            let mut missing = core.store.shows_without_languages(library)?;
            for row in &mut rows {
                row.missing_languages = missing.remove(&row.id).unwrap_or_default();
            }
            let without_nfo = libraries_without_nfo(core)?;
            for row in rows.iter_mut().filter(|row| without_nfo.contains(&row.library_id)) {
                forget_missing_nfo(&mut row.attention);
            }
            Ok(rows)
        })
    }

    /// The episodes of a show by number; those without a number come last.
    ///
    /// `name_differs` is as in [`Self::movies`].
    pub fn episodes(&self, show: ShowId) -> Reply<Vec<EpisodeRow>> {
        self.run(move |core| {
            let mut rows = core.store.episode_rows(show)?;
            let Some(library) = core.store.show(show)?.map(|show| show.library_id) else { return Ok(rows) };
            let wrong_names = core.wrong_names.items();
            let damaged: HashSet<ItemRef> =
                damaged_episodes(core, None, Some(show))?.into_iter().map(|(_, episode)| episode).collect();
            let is_without_nfo = libraries_without_nfo(core)?.contains(&library);
            for row in &mut rows {
                row.name_differs = wrong_names.contains(&(library, ItemRef::Episode(row.id)));
                if damaged.contains(&ItemRef::Episode(row.id)) {
                    row.attention.push(AttentionFlag::DamagedVideo);
                }
                if is_without_nfo {
                    forget_missing_nfo(&mut row.attention);
                }
            }
            Ok(rows)
        })
    }

    pub fn movie(&self, id: MovieId) -> Reply<Option<Movie>> {
        self.run(move |core| Ok(core.store.movie(id)?))
    }

    pub fn show(&self, id: ShowId) -> Reply<Option<ShowDetail>> {
        self.run(move |core| {
            let Some(show) = core.store.show(id)? else { return Ok(None) };
            Ok(Some(ShowDetail { show, seasons: core.store.seasons(id)? }))
        })
    }

    /// The albums of one library, or of all, in no particular order.
    ///
    /// `name_differs` is as in [`Self::movies`].
    pub fn albums(&self, library: Option<LibraryId>) -> Reply<Vec<AlbumRow>> {
        refresh(&self.core);
        self.run(move |core| {
            let mut rows = core.store.album_rows(library)?;
            let wrong_names = core.wrong_names.items();
            for row in &mut rows {
                row.name_differs = wrong_names.contains(&(row.library_id, ItemRef::Album(row.id)));
            }
            let without_nfo = libraries_without_nfo(core)?;
            for row in rows.iter_mut().filter(|row| without_nfo.contains(&row.library_id)) {
                forget_missing_nfo(&mut row.attention);
            }
            Ok(rows)
        })
    }

    /// The artists with an album in one library, or in all, in no particular order.
    ///
    /// `name_differs` is as in [`Self::movies`].
    pub fn artists(&self, library: Option<LibraryId>) -> Reply<Vec<ArtistRow>> {
        refresh(&self.core);
        self.run(move |core| {
            let mut rows = core.store.artist_rows(library)?;
            let wrong_names = core.wrong_names.items();
            for row in &mut rows {
                row.name_differs = wrong_names.contains(&(row.library_id, ItemRef::Artist(row.id)));
            }
            let without_nfo = libraries_without_nfo(core)?;
            for row in rows.iter_mut().filter(|row| without_nfo.contains(&row.library_id)) {
                forget_missing_nfo(&mut row.attention);
            }
            Ok(rows)
        })
    }

    pub fn artist(&self, id: ArtistId) -> Reply<Option<Artist>> {
        self.run(move |core| Ok(core.store.artist(id)?))
    }

    /// An album with its tracks by disc and number.
    pub fn album(&self, id: AlbumId) -> Reply<Option<(Album, Vec<Track>)>> {
        self.run(move |core| {
            let Some(album) = core.store.album(id)? else { return Ok(None) };
            Ok(Some((album, core.store.tracks(id)?)))
        })
    }

    /// The show a season or episode belongs to.
    pub fn show_of(&self, item: ItemRef) -> Reply<Option<ShowId>> {
        self.run(move |core| Ok(core.store.show_of(item)?))
    }

    pub fn episode(&self, id: EpisodeId) -> Reply<Option<Episode>> {
        self.run(move |core| Ok(core.store.episode(id)?))
    }

    pub fn movie_sets(&self) -> Reply<Vec<MovieSet>> {
        self.run(|core| Ok(core.store.movie_sets()?))
    }

    /// The movies the providers list for the sets, also those nobody owns. Sets without a known list are left out.
    pub fn set_lists(&self) -> Reply<HashMap<MovieSetId, Vec<ListedMovie>>> {
        self.run(|core| Ok(core.store.set_lists()?))
    }

    /// Per movie its titles, cast and directors in lower case, one per line.
    pub fn movie_search_texts(&self) -> Reply<Vec<(MovieId, String)>> {
        self.run(|core| Ok(core.store.movie_search_texts()?))
    }

    /// Per show its titles, cast, directors and creators in lower case, one per line.
    pub fn show_search_texts(&self) -> Reply<Vec<(ShowId, String)>> {
        self.run(|core| Ok(core.store.show_search_texts()?))
    }

    /// Where a media file is, e.g. to show it in the file manager.
    pub fn file_path(&self, file: MediaFileId) -> Reply<Option<PathBuf>> {
        self.run(move |core| Ok(core.store.file_path(file)?))
    }
}

fn libraries_without_nfo(core: &Core) -> Result<HashSet<LibraryId>> {
    let default = core.store.settings()?.default_profile;
    let libraries = core.store.libraries()?.into_iter();
    Ok(libraries.filter(|library| !library.effective_profile(&default).write_nfo).map(|library| library.id).collect())
}

fn forget_missing_nfo(attention: &mut Vec<AttentionFlag>) {
    attention.retain(|flag| *flag != AttentionFlag::MissingNfo);
}
