//! The folders the system reports changes for, and what such a report means.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use mm_domain::ids::{LibraryId, RootId};
use mm_domain::library::{Library, LibraryRoot};
use notify::event::{CreateKind, ModifyKind};
use notify::{ErrorKind, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

use super::Signal;

/// What a change is about.
#[derive(Debug, PartialEq, Eq)]
pub enum Touched {
    /// Relative to its root.
    Path(RootId, PathBuf),
    /// A root folder itself, or more than the system could keep apart.
    Everything,
}

pub struct Folders {
    sender: Sender<Signal>,
    /// Only while there is something to watch.
    watcher: Option<RecommendedWatcher>,
    watched: HashSet<PathBuf>,
}

impl Folders {
    pub fn new(sender: Sender<Signal>) -> Self {
        Self { sender, watcher: None, watched: HashSet::new() }
    }

    /// Watches these folders and no others. One that is away is tried again the next time.
    pub fn follow(&mut self, wanted: HashSet<PathBuf>) {
        if wanted.is_empty() {
            (self.watcher, self.watched) = (None, wanted);
            return;
        }
        if self.watcher.is_none() {
            let sender = self.sender.clone();
            let watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
                // A scan reads.
                if !matches!(&event, Ok(event) if event.kind.is_access()) {
                    let _ = sender.send(Signal::Files(event));
                }
            });
            self.watcher = watcher.inspect_err(|error| tracing::warn!(%error, "folders cannot be watched")).ok();
        }
        let Some(watcher) = &mut self.watcher else { return };
        for gone in self.watched.extract_if(|path| !wanted.contains(path)) {
            if let Err(error) = watcher.unwatch(&gone) {
                tracing::debug!(%error, "was not watched any more");
            }
        }
        for path in wanted {
            // Again for all: a folder that was away and came back is another one to the system.
            match watcher.watch(&path, RecursiveMode::Recursive) {
                Ok(()) => {
                    self.watched.insert(path);
                }
                Err(error) if matches!(error.kind, ErrorKind::PathNotFound) => {
                    tracing::debug!(path = %path.display(), "is away and not watched");
                }
                Err(error) => tracing::warn!(%error, path = %path.display(), "cannot be watched"),
            }
        }
    }

    #[cfg(test)]
    pub fn watched(&self) -> &HashSet<PathBuf> {
        &self.watched
    }
}

fn roots(libraries: &[Library]) -> impl Iterator<Item = (&Library, &LibraryRoot)> {
    libraries.iter().flat_map(|library| library.roots.iter().map(move |root| (library, root)))
}

/// The library of each root that has something to do with one of `paths`; all when there are none.
pub fn around(paths: &[PathBuf], libraries: &[Library]) -> impl Iterator<Item = LibraryId> {
    let is_meant =
        |root: &PathBuf| paths.is_empty() || paths.iter().any(|path| path.starts_with(root) || root.starts_with(path));
    roots(libraries).filter(move |(_, root)| is_meant(&root.path)).map(|(library, _)| library.id)
}

/// The libraries a report is about. Noise is left out.
pub fn touched(event: &Event, libraries: &[Library]) -> Vec<(LibraryId, Touched)> {
    if event.need_rescan() {
        return around(&event.paths, libraries).map(|library| (library, Touched::Everything)).collect();
    }
    // Reported late for a new folder, or says nothing about its content.
    let is_harmless_for_root =
        matches!(event.kind, EventKind::Create(CreateKind::Folder) | EventKind::Modify(ModifyKind::Metadata(_)));
    let mut touched = Vec::new();
    for path in &event.paths {
        for (library, root) in roots(libraries) {
            match path.strip_prefix(&root.path) {
                Ok(inside) if !inside.as_os_str().is_empty() => {
                    if !mm_scan::is_noise(inside, library.kind) {
                        touched.push((library.id, Touched::Path(root.id, inside.to_owned())));
                    }
                }
                Ok(_) if is_harmless_for_root => {}
                Ok(_) => touched.push((library.id, Touched::Everything)),
                Err(_) => {}
            }
        }
    }
    touched
}
