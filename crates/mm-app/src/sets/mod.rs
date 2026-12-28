//! Movie sets. A movie names its set in its metadata, as NFO files do; the library keeps one entry per set.

mod files;

use mm_domain::ids::{ItemRef, LibraryId, MovieId, MovieSetId};
use mm_domain::jobs::ItemError;
use mm_domain::locks::LockableField;
use mm_domain::locks::LockedFields;
use mm_domain::movies::{Movie, MovieSet, SetReference};
use mm_store::Store;

pub(crate) use files::{SetFolder, gather, write_files};

use crate::app::Core;
use crate::edit::{Saved, lock, take_changes};
use crate::items::Scope;
use crate::nfo::{NfoMode, save_movie};
use crate::{App, AppEvent, Error, Files, Reply};

impl App {
    /// Creates a set when the id of `before` is [`MovieSetId::NEW`], or stores what differs from what the page showed, like
    /// [`Self::save_movie`]: name, plot, locks and movies; `movies` is the order they are shown in. Movies that come or go
    /// get their NFO written again.
    ///
    /// Fails with [`Error::NoTitle`] without a name.
    pub fn save_movie_set(&self, before: MovieSet, after: MovieSet, files: Files) -> Reply<Saved<MovieSet>> {
        self.change(files, ItemRef::MovieSet(before.id), move |core| {
            if after.name.trim().is_empty() {
                return Err(Error::NoTitle);
            }
            let set = if before.id == MovieSetId::NEW {
                after.clone()
            } else {
                let mut set = find(&core.store, before.id)?.ok_or(Error::NotFound)?;
                take_changes!(set, before, after; name, sort_name, plot, ids);
                lock(&mut set.locked, &before.locked, &after.locked);
                set.movies = merge_movies(&before.movies, &after.movies, set.movies);
                set
            };
            let (item, problems) = store(core, set)?;
            Ok(Saved { item, problems })
        })
    }

    /// Removes a set; its movies stay, without a set.
    pub fn remove_movie_set(&self, id: MovieSetId, files: Files) -> Reply<Vec<ItemError>> {
        self.change(files, ItemRef::MovieSet(id), move |core| {
            let mut set = find(&core.store, id)?.ok_or(Error::NotFound)?;
            set.movies.clear();
            let (_, problems) = store(core, set)?;
            core.store.remove_items(&[ItemRef::MovieSet(id)])?;
            Ok(problems)
        })
    }
}

pub(crate) fn find(store: &Store, id: MovieSetId) -> mm_store::Result<Option<MovieSet>> {
    Ok(store.movie_sets()?.into_iter().find(|set| set.id == id))
}

/// The new order, without the movies that left the set meanwhile, and with those that joined it at the end.
fn merge_movies(before: &[MovieId], after: &[MovieId], now: Vec<MovieId>) -> Vec<MovieId> {
    if before == after {
        return now;
    }
    let has_left = |movie: &MovieId| before.contains(movie) && !now.contains(movie);
    let has_joined = |movie: &&MovieId| !before.contains(movie) && !after.contains(movie);
    let stay = after.iter().filter(|movie| !has_left(movie));
    stay.chain(now.iter().filter(has_joined)).copied().collect()
}

/// Stores a set and tells its movies about it. The caller holds `Core::change_items`.
pub(crate) fn store(core: &Core, mut set: MovieSet) -> mm_store::Result<(MovieSet, Vec<ItemError>)> {
    let store = &core.store;
    let before = if set.id == MovieSetId::NEW { None } else { find(store, set.id)? };
    let old_movies = before.as_ref().map_or_default(|set| set.movies.clone());
    let has_new_text =
        before.as_ref().is_none_or(|old| (&old.name, &old.plot, &old.ids) != (&set.name, &set.plot, &set.ids));
    if let Some(before) = &before {
        // Nobody edits files, and the ones the caller knows may be outdated.
        set.files.clone_from(&before.files);
    }
    let id = store.save_movie_sets(std::slice::from_ref(&set))?[0];
    set.id = id;

    let mut problems = Vec::new();
    let mut libraries: Vec<Scope> = Vec::new();
    let left = old_movies.iter().filter(|movie| !set.movies.contains(movie));
    for movie in set.movies.iter().chain(left) {
        let is_member = set.movies.contains(movie);
        let is_moved = is_member != old_movies.contains(movie);
        if (is_moved || has_new_text)
            && let Some(movie) = store.movie(*movie)?
        {
            let scope = scope_of(store, &mut libraries, movie.library_id)?;
            problems.extend(tell(core, &scope, movie, is_member.then_some(&set), is_moved)?);
        }
    }
    if let Some(before) = &before {
        problems.extend(files::follow_name(core, before, &set)?);
    }
    problems.extend(write_files(core, id, NfoMode::Auto)?);
    // Both can fail to move the same folder.
    problems.dedup();
    for scope in libraries {
        core.events.send(AppEvent::ItemsChanged(scope.library.id));
    }
    // Also for a set without movies: it is a change to what lists show.
    core.events.note_change();
    let set = find(store, id)?.ok_or(mm_store::Error::ItemNotFound(ItemRef::MovieSet(id)))?;
    Ok((set, problems))
}

fn scope_of(store: &Store, known: &mut Vec<Scope>, id: LibraryId) -> mm_store::Result<Scope> {
    if let Some(scope) = known.iter().find(|scope| scope.library.id == id) {
        return Ok(scope.clone());
    }
    let scope = Scope::load(store, id)?;
    known.push(scope.clone());
    Ok(scope)
}

fn tell(
    core: &Core,
    scope: &Scope,
    mut movie: Movie,
    set: Option<&MovieSet>,
    is_moved: bool,
) -> mm_store::Result<Vec<ItemError>> {
    movie.metadata.set = set.map(reference);
    if is_moved && scope.settings.lock_edited_fields {
        movie.locked.fields.insert(LockableField::MovieSet);
    }
    save_movie(core, scope, movie, NfoMode::Auto)
}

fn reference(set: &MovieSet) -> SetReference {
    SetReference { name: set.name.clone(), plot: set.plot.clone(), ids: set.ids.clone() }
}

/// All sets, to find those of many movies.
pub(crate) struct Sets(Vec<MovieSet>);

impl Sets {
    pub fn load(store: &Store) -> mm_store::Result<Self> {
        Ok(Self(store.movie_sets()?))
    }

    /// Puts a movie into the set its metadata names; a new set is stored at once. A set the user renamed keeps its name,
    /// and the movie learns it.
    pub fn link(&mut self, store: &Store, movie: &mut Movie) -> mm_store::Result<()> {
        let Some(wanted) = movie.metadata.set.as_ref().filter(|set| !set.name.trim().is_empty()) else {
            movie.set_id = None;
            return Ok(());
        };
        let name = wanted.name.trim().to_lowercase();
        let has_id = |set: &&mut MovieSet| set.ids.iter().any(|id| wanted.ids.contains(id));
        let is_other = |set: &MovieSet| {
            let is_other = |id: &mm_domain::metadata::ExternalId| {
                wanted.ids.iter().any(|new| new.provider == id.provider && new.value != id.value)
            };
            set.ids.iter().any(is_other)
        };
        let position = self
            .0
            .iter_mut()
            .position(|set| has_id(&set))
            .or_else(|| self.0.iter().position(|set| set.name.trim().to_lowercase() == name && !is_other(set)));
        let set = if let Some(position) = position {
            let set = &mut self.0[position];
            let gains_ids = set.ids.is_empty() && !wanted.ids.is_empty();
            let gains_plot = set.plot.is_none() && wanted.plot.is_some() && !set.locked.contains(LockableField::Plot);
            if gains_ids {
                set.ids.clone_from(&wanted.ids);
            }
            if gains_plot {
                set.plot.clone_from(&wanted.plot);
            }
            if gains_ids || gains_plot {
                // The movies may have changed since the list was loaded.
                set.movies = find(store, set.id)?.map_or_default(|set| set.movies);
                store.save_movie_sets(std::slice::from_ref(set))?;
            }
            set
        } else {
            let mut set = MovieSet {
                id: MovieSetId::NEW,
                name: wanted.name.trim().to_owned(),
                sort_name: None,
                plot: wanted.plot.clone(),
                ids: wanted.ids.clone(),
                locked: LockedFields::default(),
                movies: Vec::<MovieId>::new(),
                files: Vec::new(),
            };
            set.id = store.save_movie_sets(std::slice::from_ref(&set))?[0];
            self.0.push(set);
            self.0.last_mut().expect("just added")
        };
        movie.set_id = Some(set.id);
        movie.metadata.set = Some(reference(set));
        Ok(())
    }
}
