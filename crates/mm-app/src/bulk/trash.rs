//! Moves items with their files to the trash.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mm_domain::files::{KnownFile, MediaFile};
use mm_domain::ids::{ItemRef, JobId, LibraryId, RootId};
use mm_domain::jobs::{ItemError, JobKind};
use mm_domain::movies::MovieLayout;
use mm_files::FileError;

use super::each;
use crate::App;
use crate::app::Core;
use crate::items::{Picked, Scope, Target, problem, targets};
use crate::jobs::{JobContext, Stop};
use crate::series::Series;

impl App {
    /// Moves items with all their files to the trash of the system. The folder of a movie or show goes as a whole when
    /// nothing else is in it. An item whose files cannot be moved stays. Movie sets are not touched.
    pub fn start_trash(&self, library: LibraryId, items: Vec<ItemRef>) -> JobId {
        let core = Arc::clone(&self.core);
        // Of the jobs that never run beside a scan or a rename.
        self.core.jobs.start(JobKind::Artwork, Some(library), move |job| run(&core, library, &items, job))
    }
}

struct Doomed {
    /// All of them leave the library.
    items: Vec<ItemRef>,
    label: String,
    root: RootId,
    /// The folder if it belongs to the items alone.
    folder: Option<PathBuf>,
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
        let Some((owner, doomed)) = doomed.filter(|(owner, _)| *owner == library) else { return Ok(None) };
        let known = core.store.known_files(owner)?;
        let problems = trash(core, &scope, doomed, &known);
        job.items_changed(library);
        Ok(Some(problems?))
    })
}

fn movie(core: &Core, id: mm_domain::ids::MovieId) -> mm_store::Result<Option<(LibraryId, Doomed)>> {
    Ok(core.store.movie(id)?.map(|movie| {
        let has_folder = movie.layout != MovieLayout::SharedFolder && !movie.folder.as_os_str().is_empty();
        let doomed = Doomed {
            items: vec![ItemRef::Movie(id)],
            label: movie.metadata.title,
            root: movie.root_id,
            folder: has_folder.then_some(movie.folder),
            files: movie.files,
        };
        (movie.library_id, doomed)
    }))
}

fn show(core: &Core, id: mm_domain::ids::ShowId, picked: &Picked) -> mm_store::Result<Option<(LibraryId, Doomed)>> {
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
    let mut folder = None;
    if picked.show {
        items.push(ItemRef::Show(id));
        files.extend(series.show.files);
        folder = Some(series.show.folder).filter(|folder| !folder.as_os_str().is_empty());
    }
    Ok(Some((library, Doomed { items, label, root, folder, files })))
}

fn trash(core: &Core, scope: &Scope, doomed: Doomed, known: &[KnownFile]) -> Result<Vec<ItemError>, mm_store::Error> {
    let Doomed { items, label, root: root_id, folder, files } = doomed;
    let failed = |error: &FileError| {
        tracing::warn!(%error, label, "cannot be moved to the trash");
        problem(items[0], &label, error.code())
    };
    let Some(first) = items.first() else { return Ok(Vec::new()) };
    let root = match scope.open_root(root_id) {
        Ok(root) => root,
        Err(error) => return Ok(vec![problem(*first, &label, error.code())]),
    };
    let own: HashSet<ItemRef> = items.iter().copied().collect();
    let is_others =
        |path: &Path, folder: &Path| path.starts_with(folder) && !files.iter().any(|file| file.path == path);
    let holds_others = |folder: &Path| {
        let library_root = scope.library.roots.iter().find(|root| root.id == root_id).map(|root| &root.path);
        let unassigned = core.unassigned.of(&scope.library);
        let mut unassigned = unassigned.iter().filter_map(|path| path.strip_prefix(library_root?).ok());
        known.iter().any(|file| {
            file.root_id == root_id
                && !file.missing
                && is_others(&file.path, folder)
                && !file.owners.iter().all(|owner| own.contains(owner))
        }) || unassigned.any(|path| path.starts_with(folder))
    };
    let paths: Vec<PathBuf> = match folder.filter(|folder| !holds_others(folder)) {
        Some(folder) => vec![folder],
        None => files.iter().filter(|file| !file.missing).map(|file| file.path.clone()).collect(),
    };
    let mut problems = Vec::new();
    let mut seen = HashSet::new();
    for path in paths.iter().filter(|path| seen.insert(*path)) {
        match core.services.move_to_trash(&root, path) {
            // Whoever took it away did the same.
            Ok(()) | Err(FileError::NotFound) => {}
            Err(error) => problems.push(failed(&error)),
        }
    }
    if problems.is_empty() {
        core.store.remove_items(&items)?;
    }
    problems.truncate(1);
    Ok(problems)
}
