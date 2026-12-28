//! The folder with NFO and artwork of a set, for servers that read one.

use std::path::{Path, PathBuf};

use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, MovieSetId, RootId};
use mm_domain::jobs::{ErrorCode, ItemError};
use mm_domain::movies::MovieSet;
use mm_domain::profile::{MediaServer, Profile};
use mm_files::{FileError, LibraryRoot};
use mm_naming::names::{Image, set_artwork, set_folder, set_nfo};
use mm_nfo::sets::{MovieSetNfo, read, write};
use mm_store::Store;

use super::find;
use crate::app::Core;
use crate::items::{Scope, is_ignored, problem};
use crate::nfo::{NfoMode, Writer};

/// The kinds a set can have an image of.
const IMAGES: [ArtworkKind; 7] = [
    ArtworkKind::Poster,
    ArtworkKind::Fanart,
    ArtworkKind::Banner,
    ArtworkKind::Clearlogo,
    ArtworkKind::Clearart,
    ArtworkKind::Disc,
    ArtworkKind::Landscape,
];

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

/// Gives the folder of a renamed set its new name. `set` is stored already. The folder can also be one the user keeps
/// movies in: then only the files of the set move.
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
    let own = own_files(store, &old, set)?;
    let moves = match old.root.others_in(&old.folder, own.iter().map(PathBuf::as_path), is_ignored) {
        Ok(others) if others.is_empty() => vec![(old.folder.clone(), new.folder.clone())],
        Ok(_) => {
            let target = |path: &PathBuf| Some((path.clone(), new.folder.join(path.strip_prefix(&old.folder).ok()?)));
            own.iter().filter_map(target).collect()
        }
        Err(FileError::NotFound) => return Ok(Vec::new()),
        Err(error) => return Ok(kept(set, &error)),
    };
    let mut problems = Vec::new();
    let mut renamed = set.clone();
    for (from, to) in moves {
        let is_folder = from == old.folder;
        let result = if is_folder { Ok(()) } else { old.root.create_folders(&new.folder) };
        match result.and_then(|()| old.root.rename(&from, &to)) {
            Ok(()) => {
                for file in &mut renamed.files {
                    match file.path.strip_prefix(&from) {
                        Ok(name) if name.as_os_str().is_empty() => file.path.clone_from(&to),
                        Ok(name) => file.path = to.join(name),
                        Err(_) => {}
                    }
                }
            }
            Err(FileError::NotFound) => {}
            Err(error) => problems = kept(set, &error),
        }
    }
    if renamed != *set {
        store.save_movie_sets(&[renamed])?;
    }
    Ok(problems)
}

fn kept(set: &MovieSet, error: &FileError) -> Vec<ItemError> {
    tracing::warn!(%error, "files of a set keep their old place");
    vec![problem(ItemRef::MovieSet(set.id), &set.name, error.code())]
}

/// The files in the folder that are of the set: those the library knows as such, and those with the name of one that no
/// other item has.
fn own_files(store: &Store, place: &SetFolder, set: &MovieSet) -> mm_store::Result<Vec<PathBuf>> {
    let mut own: Vec<PathBuf> = set.files.iter().map(|file| file.path.clone()).collect();
    own.retain(|path| path.starts_with(&place.folder));
    let known = store.known_files(place.scope.library.id)?;
    let is_of_others = |path: &Path| {
        let mut same = known.iter().filter(|file| Some(file.root_id) == place.root_id && file.path == path);
        same.any(|file| file.owners.iter().any(|owner| *owner != ItemRef::MovieSet(set.id)))
    };
    // The servers may have been others when the files were written.
    let servers = [MediaServer::Kodi, MediaServer::Emby].into();
    let profile = Profile { servers, ..place.scope.profile().clone() };
    let images = IMAGES.into_iter().flat_map(|kind| {
        ["jpg", "png", "webp"].map(|extension| set_artwork(&profile, Image { kind, extension, number: 1 }))
    });
    for name in images.flatten().chain(set_nfo(&profile)) {
        let path = place.folder.join(name);
        let exists = place.root.resolve(&path).is_ok_and(|path| path.is_file());
        if exists && !own.contains(&path) && !is_of_others(&path) {
            own.push(path);
        }
    }
    Ok(own)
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
