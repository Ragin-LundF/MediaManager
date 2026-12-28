//! The folder with NFO and artwork of a set, for servers that read one.

use std::path::{Path, PathBuf};

use mm_domain::ids::{ItemRef, MovieSetId, RootId};
use mm_domain::jobs::{ErrorCode, ItemError};
use mm_domain::movies::MovieSet;
use mm_files::{FileError, LibraryRoot};
use mm_naming::names::{set_folder, set_nfo};
use mm_nfo::sets::{MovieSetNfo, read, write};
use mm_store::Store;

use super::find;
use crate::app::Core;
use crate::items::{Scope, problem};
use crate::nfo::{NfoMode, Writer};

/// Where the files of a set belong.
pub struct SetFolder {
    pub scope: Scope,
    pub root: LibraryRoot,
    /// `None` outside of the library: the database cannot keep such files.
    pub root_id: Option<RootId>,
    /// Relative to the root. It may not exist yet.
    pub folder: PathBuf,
}

impl SetFolder {
    /// `None` when the library of its movies has no folder for sets.
    pub fn of(store: &Store, set: &MovieSet) -> mm_store::Result<Option<Result<Self, FileError>>> {
        let Some(movie) = set.movies.first().map(|movie| store.movie(*movie)).transpose()?.flatten() else {
            return Ok(None);
        };
        let scope = Scope::load(store, movie.library_id)?;
        let Some(info) = scope.library.set_info_folder.clone() else { return Ok(None) };
        Ok(Some(Self::open(scope, &info, &set_folder(&set.name))))
    }

    fn open(scope: Scope, info: &Path, name: &str) -> Result<Self, FileError> {
        if name.is_empty() {
            return Err(FileError::InvalidPath);
        }
        let inside = scope.library.roots.iter().find_map(|root| Some((root, info.strip_prefix(&root.path).ok()?)));
        let (root, root_id, folder) = match inside {
            Some((root, relative)) => (LibraryRoot::open(&root.path)?, Some(root.id), relative.join(name)),
            None => (LibraryRoot::open(info)?, None, PathBuf::from(name)),
        };
        Ok(Self { scope, root, root_id, folder })
    }
}

/// Gives the folder of a renamed set its new name. `set` is stored already.
pub fn follow_name(core: &Core, before: &MovieSet, set: &MovieSet) -> mm_store::Result<Vec<ItemError>> {
    let store = &core.store;
    let old_name = set_folder(&before.name);
    if old_name == set_folder(&set.name) {
        return Ok(Vec::new());
    }
    let (Some(Ok(old)), Some(Ok(new))) = (SetFolder::of(store, before)?, SetFolder::of(store, set)?) else {
        return Ok(Vec::new());
    };
    let is_same_place = (old.scope.library.id, old.root_id) == (new.scope.library.id, new.root_id);
    let is_shared = || {
        mm_store::Result::Ok(
            store.movie_sets()?.iter().any(|other| other.id != set.id && set_folder(&other.name) == old_name),
        )
    };
    if !is_same_place || is_shared()? {
        return Ok(Vec::new());
    }
    match old.root.rename(&old.folder, &new.folder) {
        Ok(()) => {
            let mut set = set.clone();
            for file in &mut set.files {
                if let Ok(name) = file.path.strip_prefix(&old.folder) {
                    file.path = new.folder.join(name);
                }
            }
            store.save_movie_sets(&[set])?;
            Ok(Vec::new())
        }
        Err(FileError::NotFound) => Ok(Vec::new()),
        Err(error) => {
            tracing::warn!(%error, "the folder of a set keeps its old name");
            Ok(vec![problem(ItemRef::MovieSet(set.id), &set.name, error.code())])
        }
    }
}

/// Writes the NFO files of a set where a server of the profile reads one.
pub fn write_files(core: &Core, id: MovieSetId, mode: NfoMode) -> mm_store::Result<Vec<ItemError>> {
    let Some(mut set) = find(&core.store, id)? else { return Ok(Vec::new()) };
    let failed = |code: ErrorCode, set: &MovieSet| vec![problem(ItemRef::MovieSet(id), &set.name, code)];
    let place = match SetFolder::of(&core.store, &set)? {
        None => return Ok(Vec::new()),
        Some(Ok(place)) => place,
        Some(Err(error)) => return Ok(failed(error.code(), &set)),
    };
    let names = set_nfo(place.scope.profile());
    if !mode.writes(&place.scope) || names.is_empty() {
        return Ok(Vec::new());
    }
    if let Err(error) = place.root.create_folders(&place.folder) {
        return Ok(failed(error.code(), &set));
    }
    let nfo = MovieSetNfo {
        title: set.name.clone(),
        sort_title: set.sort_name.clone(),
        plot: set.plot.clone(),
        ids: set.ids.clone(),
        locked: set.locked.all,
        artwork: Vec::new(),
    };
    let root_id = place.root_id.unwrap_or(RootId::NEW);
    let writer = Writer { core, scope: &place.scope, root: &place.root, root_id, mode };
    let mut files = set.files.clone();
    let mut result = Ok(());
    for name in names {
        let is_damaged = |bytes: &[u8]| read(bytes).map(|read| read.damaged);
        let written =
            writer.write(&place.folder, &name, &mut files, is_damaged, |old, options| write(&nfo, old, options));
        result = result.and(written);
    }
    if place.root_id.is_some() && files != set.files {
        set.files = files;
        core.store.save_movie_sets(std::slice::from_ref(&set))?;
    }
    Ok(result.err().map_or_else(Vec::new, |code| failed(code, &set)))
}
