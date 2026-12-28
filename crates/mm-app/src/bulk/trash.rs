//! Moves items with their files to the trash.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mm_domain::files::MediaFile;
use mm_domain::ids::{ItemRef, JobId, LibraryId, MovieId, RootId, ShowId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::movies::MovieLayout;
use mm_files::FileError;

use super::each;
use crate::App;
use crate::app::Core;
use crate::items::{Picked, Scope, Target, others_in, problem, targets, videos};
use crate::jobs::{JobContext, Stop};
use crate::series::Series;

impl App {
    /// Moves items with all their files to the trash of the system. The folders of a movie or show go as a whole when
    /// nothing else is in them; if there is, it stays and the folder is reported as [`ErrorCode::OthersLeft`]. An item
    /// whose files cannot be moved stays. Movie sets are not touched.
    pub fn start_trash(&self, library: LibraryId, items: Vec<ItemRef>) -> JobId {
        let core = Arc::clone(&self.core);
        self.core.jobs.start(JobKind::Trash, Some(library), move |job| run(&core, library, &items, job))
    }
}

struct Doomed {
    /// All of them leave the library.
    items: Vec<ItemRef>,
    label: String,
    root: RootId,
    /// Folders that go as a whole if nothing else is in them.
    folders: Vec<PathBuf>,
    files: Vec<MediaFile>,
}

fn run(core: &Core, library: LibraryId, items: &[ItemRef], job: &JobContext) -> Result<(), Stop> {
    let scope = Scope::load(&core.store, library)?;
    each(core, &targets(&core.store, items)?, job, |target| {
        let doomed = match target {
            Target::Movie(id) => movie(core, *id)?,
            Target::Show(id, picked) => show(core, *id, picked)?,
            Target::Set(_) => return Ok(Some(Vec::new())),
        };
        let Some((_, doomed)) = doomed.filter(|(owner, _)| *owner == library) else { return Ok(None) };
        let problems = trash(core, &scope, &doomed);
        job.items_changed(library);
        Ok(Some(problems?))
    })
}

fn movie(core: &Core, id: MovieId) -> mm_store::Result<Option<(LibraryId, Doomed)>> {
    Ok(core.store.movie(id)?.map(|movie| {
        let mut folders = Vec::new();
        if movie.layout != MovieLayout::SharedFolder {
            // The parts can have folders of their own, like `Heat CD1` and `Heat CD2`.
            let of_parts = videos(&movie.files).filter_map(|video| video.path.parent()).map(Path::to_owned);
            folders.extend(of_parts.filter(|folder| !folder.starts_with(&movie.folder)));
            folders.push(movie.folder);
        }
        let doomed = Doomed {
            items: vec![ItemRef::Movie(id)],
            label: movie.metadata.title,
            root: movie.root_id,
            folders,
            files: movie.files,
        };
        (movie.library_id, doomed)
    }))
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
        folders.push(series.show.folder);
    }
    Ok(Some((library, Doomed { items, label, root, folders, files })))
}

fn trash(core: &Core, scope: &Scope, doomed: &Doomed) -> Result<Vec<ItemError>, mm_store::Error> {
    let Doomed { items, label, files, .. } = doomed;
    let Some(first) = items.first() else { return Ok(Vec::new()) };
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
    for folder in doomed.folders.iter().filter(|folder| !folder.as_os_str().is_empty()) {
        // The disk decides, not the library: what was copied there since the last scan must stay.
        match others_in(&root, folder, files) {
            Ok(others) if others.is_empty() => paths.push(folder),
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
        match core.services.move_to_trash(&root, path) {
            Ok(()) | Err(FileError::NotFound) => {}
            Err(error) => return Ok(failed(&error)),
        }
    }
    core.store.remove_items(items)?;
    Ok(left)
}
