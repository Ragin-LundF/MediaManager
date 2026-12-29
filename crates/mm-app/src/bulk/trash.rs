//! Moves items with their files to the trash.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use mm_domain::files::{KnownFile, MediaFile};
use mm_domain::ids::{ItemRef, JobId, LibraryId, MovieId, RootId, ShowId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::movies::MovieLayout;
use mm_files::FileError;

use crate::app::Core;
use crate::items::{Picked, Scope, Target, others_in, problem};
use crate::jobs::Stop;
use crate::preview::Outcome;
use crate::series::Series;
use crate::{App, Files, ItemWork};

impl App {
    /// Moves items with all their files to the trash of the system. The folders of a movie or show go as a whole when
    /// nothing else is in them; if there is, it stays and the folder is reported as [`ErrorCode::OthersLeft`]. An item
    /// whose files cannot be moved stays. Movie sets are not touched.
    pub fn start_trash(&self, library: LibraryId, items: Vec<ItemRef>, files: Files) -> JobId {
        self.start_work(JobKind::Trash, library, items, ItemWork::Trash, files)
    }
}

struct Folder {
    path: PathBuf,
    /// Other titles lie in it too, which is nothing to report.
    is_shared: bool,
}

struct Doomed {
    /// All of them leave the library.
    items: Vec<ItemRef>,
    label: String,
    root: RootId,
    /// Folders that go as a whole if nothing else is in them.
    folders: Vec<Folder>,
    files: Vec<MediaFile>,
}

pub(crate) fn trasher(core: &Core, library: LibraryId) -> Result<impl Fn(&Core, &Target) -> Outcome + use<>, Stop> {
    let scope = Scope::load(&core.store, library)?;
    Ok(move |core: &Core, target: &Target| {
        let doomed = match target {
            Target::Movie(id) => movie(core, *id)?,
            Target::Show(id, picked) => show(core, *id, picked)?,
            // Nothing deletes music.
            Target::Album(_) | Target::Artist(_) => None,
            Target::Set(_) => return Ok(Some((library, Vec::new()))),
        };
        let Some((_, doomed)) = doomed.filter(|(owner, _)| *owner == library) else { return Ok(None) };
        Ok(Some((library, trash(core, &scope, &doomed)?)))
    })
}

fn movie(core: &Core, id: MovieId) -> mm_store::Result<Option<(LibraryId, Doomed)>> {
    let Some(movie) = core.store.movie(id)? else { return Ok(None) };
    // Parts and versions can have folders of their own, like `Heat CD1` and `Heat CD2`.
    let elsewhere = movie.files.iter().filter(|file| !file.path.starts_with(&movie.folder));
    let elsewhere: BTreeSet<&Path> = elsewhere.filter_map(|file| file.path.parent()).collect();
    let known = if elsewhere.is_empty() { Vec::new() } else { core.store.known_files(movie.library_id)? };
    let is_of_other = |file: &KnownFile| !file.missing && file.owners.iter().any(|owner| *owner != ItemRef::Movie(id));
    let is_shared = |folder: &Path| {
        known.iter().any(|file| file.root_id == movie.root_id && file.path.starts_with(folder) && is_of_other(file))
    };
    let mut folders: Vec<Folder> =
        elsewhere.into_iter().map(|path| Folder { path: path.to_owned(), is_shared: is_shared(path) }).collect();
    folders.push(Folder { path: movie.folder, is_shared: movie.layout == MovieLayout::SharedFolder });
    let doomed = Doomed {
        items: vec![ItemRef::Movie(id)],
        label: movie.metadata.title,
        root: movie.root_id,
        folders,
        files: movie.files,
    };
    Ok(Some((movie.library_id, doomed)))
}

fn show(core: &Core, id: ShowId, picked: &Picked) -> mm_store::Result<Option<(LibraryId, Doomed)>> {
    let Some(series) = Series::load(&core.store, id)? else { return Ok(None) };
    let (library, root, label) = (series.show.library_id, series.show.root_id, series.show.metadata.title.clone());
    let picked = series.resolve(picked);
    // Episodes in the same file go together.
    let videos: HashSet<PathBuf> = series
        .episodes
        .iter()
        .filter(|episode| picked.episodes.contains(&episode.id))
        .flat_map(|episode| episode.files.iter().map(|file| file.path.clone()))
        .collect();
    let episodes = series.episodes.iter().filter(|episode| {
        picked.episodes.contains(&episode.id) || episode.files.iter().any(|file| videos.contains(&file.path))
    });
    let episodes: Vec<_> = episodes.cloned().collect();
    let seasons: Vec<_> = series.seasons.into_iter().filter(|season| picked.seasons.contains(&season.id)).collect();
    let mut items: Vec<ItemRef> = episodes.iter().map(|episode| ItemRef::Episode(episode.id)).collect();
    items.extend(seasons.iter().map(|season| ItemRef::Season(season.id)));
    let mut files: Vec<MediaFile> = episodes.into_iter().flat_map(|episode| episode.files).collect();
    files.extend(seasons.into_iter().flat_map(|season| season.files));
    let mut folders = Vec::new();
    if picked.show {
        items.push(ItemRef::Show(id));
        files.extend(series.show.files);
        folders.push(Folder { path: series.show.folder, is_shared: false });
    }
    Ok(Some((library, Doomed { items, label, root, folders, files })))
}

fn trash(core: &Core, scope: &Scope, doomed: &Doomed) -> Result<Vec<ItemError>, mm_store::Error> {
    let Doomed { items, label, files, .. } = doomed;
    let Some(first) = items.first() else { return Ok(Vec::new()) };
    core.note_title(label);
    let failed = |error: &FileError| {
        tracing::warn!(%error, label, "cannot be moved to the trash");
        vec![problem(*first, label, error.code())]
    };
    let root = match scope.open_root(doomed.root) {
        Ok(root) => root,
        Err(error) => return Ok(failed(&error)),
    };
    let mut paths: Vec<&Path> = Vec::new();
    let mut left = Vec::new();
    for Folder { path: folder, is_shared } in &doomed.folders {
        if folder.as_os_str().is_empty() || paths.iter().any(|path| folder.starts_with(path)) {
            continue;
        }
        // The disk decides, not the library: what was copied there since the last scan must stay.
        match others_in(&root, folder, files) {
            Ok(others) if others.is_empty() => paths.push(folder),
            Ok(_) if *is_shared => {}
            Ok(others) => {
                tracing::info!(folder = %folder.display(), first = %others[0].display(), "not only files of the item");
                left.push(ItemError { item: None, label: folder.display().to_string(), code: ErrorCode::OthersLeft });
            }
            // Whoever took it away did the same.
            Err(FileError::NotFound) => {}
            Err(error) => return Ok(failed(&error)),
        }
    }
    for file in files.iter().filter(|file| !file.missing) {
        if !paths.iter().any(|path| file.path.starts_with(path)) {
            paths.push(&file.path);
        }
    }
    let mut seen = HashSet::new();
    for path in paths.into_iter().filter(|path| seen.insert(*path)) {
        match core.move_to_trash(&root, path) {
            Ok(()) | Err(FileError::NotFound) => {}
            Err(error) => return Ok(failed(&error)),
        }
    }
    core.store.remove_items(items)?;
    Ok(left)
}
