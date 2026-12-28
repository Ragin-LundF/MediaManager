//! Corrects what a scan took a folder of a mixed library for: a series for movies, or the other way round.
//!
//! The titles are forgotten, and the next scan finds the files as what the user said. No file changes.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use mm_domain::files::KnownFolder;
use mm_domain::ids::{ItemRef, JobId, LibraryId, RootId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::library::LibraryKind;
use mm_scan::show_folder_of;

use crate::app::Core;
use crate::items::{Scope, videos};
use crate::jobs::{JobContext, Stop};
use crate::{App, Reply, names_an_episode, scan};

/// What becomes something else.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KindChange {
    /// Relative to their roots. None for movies that lie directly in a root, which cannot be a series.
    pub folders: Vec<PathBuf>,
    /// The titles in them that the library forgets: for a series also movies the user did not pick.
    pub titles: usize,
}

impl App {
    /// What [`Self::start_kind_change`] would do.
    pub fn preview_kind_change(&self, library: LibraryId, items: Vec<ItemRef>) -> Reply<KindChange> {
        self.run(move |core| {
            let (folders, titles) = change_of(core, &Scope::load(&core.store, library)?, &items)?;
            Ok(KindChange { folders: folders.into_keys().map(|(_, folder)| folder).collect(), titles: titles.len() })
        })
    }

    /// Makes series of movies and movies of series, then scans. Only for mixed libraries. The app remembers it for the
    /// folders.
    pub fn start_kind_change(&self, library: LibraryId, items: Vec<ItemRef>) -> JobId {
        let core = Arc::clone(&self.core);
        // A job, because scans and renames must not run meanwhile.
        self.core.jobs.start(JobKind::Change, Some(library), move |job| run(&core, library, &items, job))
    }
}

fn run(core: &Arc<Core>, library: LibraryId, items: &[ItemRef], job: &JobContext) -> Result<(), Stop> {
    job.set_progress(0, Some(1), String::new);
    let scope = Scope::load(&core.store, library)?;
    if scope.library.kind != LibraryKind::Mixed {
        return Err(Stop::failed("", ErrorCode::Changed));
    }
    let changes = core.change_items();
    job.check()?;
    let (folders, titles) = change_of(core, &scope, items)?;
    // Without its files, a scan would not find the title again.
    let away = folders.keys().find(|(root, folder)| {
        let root = scope.library.roots.iter().find(|known| known.id == *root);
        root.is_none_or(|root| !root.path.join(folder).is_dir())
    });
    if let Some((_, folder)) = away {
        let label = folder.display().to_string();
        job.report(ItemError { item: None, label, code: ErrorCode::NotFound });
        return Ok(());
    }
    let folders: Vec<_> =
        folders.into_iter().map(|((root_id, folder), is_show)| KnownFolder { root_id, folder, is_show }).collect();
    core.store.set_folder_kinds(&folders, &titles.into_iter().collect::<Vec<_>>())?;
    drop(changes);
    job.items_changed(library);
    job.advance(String::new);
    scan::start(core, library);
    Ok(())
}

/// Folders with whether they are shows from now on.
type Folders = BTreeMap<(RootId, PathBuf), bool>;

/// The folders of `items`, and the titles in them that are something else then.
fn change_of(core: &Core, scope: &Scope, items: &[ItemRef]) -> mm_store::Result<(Folders, HashSet<ItemRef>)> {
    let library = scope.library.id;
    let (mut folders, mut titles) = (Folders::new(), HashSet::new());
    for item in items {
        match *item {
            ItemRef::Show(id) => {
                let Some(show) = core.store.show(id)?.filter(|show| show.library_id == library) else { continue };
                folders.insert((show.root_id, show.folder), false);
                titles.insert(*item);
            }
            ItemRef::Movie(id) => {
                let Some(movie) = core.store.movie(id)?.filter(|movie| movie.library_id == library) else { continue };
                let names = videos(&movie.files).filter_map(|video| video.path.file_name()?.to_str());
                let has_episodes = names.into_iter().any(names_an_episode);
                let folder = show_folder_of(&movie.folder, has_episodes);
                if !folder.as_os_str().is_empty() {
                    folders.insert((movie.root_id, folder.to_owned()), true);
                }
            }
            ItemRef::MovieSet(_) | ItemRef::Season(_) | ItemRef::Episode(_) => {}
        }
    }
    let shows: Vec<_> = folders.iter().filter(|(_, is_show)| **is_show).map(|(folder, _)| folder).collect();
    for file in core.store.known_files(library)? {
        if shows.iter().any(|(root, folder)| *root == file.root_id && file.path.starts_with(folder)) {
            titles.extend(file.owners.into_iter().filter(|owner| matches!(owner, ItemRef::Movie(_))));
        }
    }
    Ok((folders, titles))
}
