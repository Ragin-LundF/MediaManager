//! Libraries and their root folders.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use mm_domain::ids::{LibraryId, RootId};
use mm_domain::jobs::ErrorCode;
use mm_domain::library::{Library, LibraryRoot};

use crate::app::Core;
use crate::error::io_code;
use crate::{App, AppEvent, Error, Reply, Result};

impl App {
    /// All libraries in the order they were created.
    pub fn libraries(&self) -> Reply<Vec<Library>> {
        self.run(|core| Ok(core.store.libraries()?))
    }

    /// Root folders the last scan could not reach. An offline library needs none of them.
    pub fn offline_roots(&self) -> Reply<HashSet<RootId>> {
        self.run(|core| Ok(if core.offline.is_some() { HashSet::new() } else { core.store.offline_roots()? }))
    }

    /// Creates or updates a library and gives its id. New folders are stored with links resolved. A root keeps its items
    /// when its path changes, and loses them, in the database only, when it is left out. A library can become a mixed one,
    /// nothing else. Does not scan.
    ///
    /// Fails with [`Error::NoRoots`], [`Error::RootUnreachable`] or [`Error::RootOverlaps`].
    pub fn save_library(&self, library: Library) -> Reply<LibraryId> {
        self.run(|core| save(core, library))
    }

    /// Forgets a library and its items. Nothing on disk changes.
    pub fn remove_library(&self, library: LibraryId) -> Reply<()> {
        self.run(move |core| {
            let _changes = core.change_items();
            core.store.remove_library(library)?;
            core.jobs.cancel_library(library);
            core.events.send(AppEvent::LibrariesChanged);
            Ok(())
        })
    }
}

fn save(core: &Core, mut library: Library) -> Result<LibraryId> {
    if library.roots.is_empty() {
        return Err(Error::NoRoots);
    }
    let _changes = core.change_items();
    let stored = core.store.libraries()?.into_iter().find(|stored| stored.id == library.id);
    let becomes_mixed = stored.as_ref().is_some_and(|stored| stored.kind != library.kind);
    let old_roots: Vec<LibraryRoot> = stored.map_or_default(|stored| stored.roots);
    // A folder that is offline can stay.
    for root in library.roots.iter_mut().filter(|root| !old_roots.contains(root)) {
        root.path = real_folder(&root.path)?;
    }
    let id = core.store.save_library(&library)?;
    if becomes_mixed || old_roots.iter().any(|old| !library.roots.contains(old)) {
        // Running jobs still work with the old kind or folders.
        core.jobs.cancel_library(id);
    }
    core.events.send(AppEvent::LibrariesChanged);
    Ok(id)
}

fn real_folder(path: &Path) -> Result<PathBuf> {
    let unreachable = |code| Error::RootUnreachable { path: path.to_owned(), code };
    if !path.is_absolute() {
        return Err(unreachable(ErrorCode::InvalidPath));
    }
    let real = path.canonicalize().map_err(|error| unreachable(io_code(&error)))?;
    // Reading it also proves that the app may.
    std::fs::read_dir(&real).map_err(|error| unreachable(io_code(&error)))?;
    Ok(real)
}
