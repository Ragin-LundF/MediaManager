//! Lists and details for the UI.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use mm_domain::ids::{EpisodeId, ItemRef, LibraryId, MediaFileId, MovieId, MovieSetId, ShowId};
use mm_domain::movies::{ListedMovie, Movie, MovieSet};
use mm_domain::rows::{AttentionFlag, EpisodeRow, MovieRow, ShowRow};
use mm_domain::tv::{Episode, Season, Show};

use crate::app::Core;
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
            for row in &mut rows {
                row.name_differs = wrong_names.contains(&(row.library_id, ItemRef::Movie(row.id)));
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
            for row in &mut rows {
                row.name_differs = wrong_names.contains(&(row.library_id, ItemRef::Show(row.id)));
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
            let is_without_nfo = libraries_without_nfo(core)?.contains(&library);
            for row in &mut rows {
                row.name_differs = wrong_names.contains(&(library, ItemRef::Episode(row.id)));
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
