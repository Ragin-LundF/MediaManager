//! Tells media servers which folders changed, once it is quiet: many changes make one message.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mm_domain::jobs::JobKind;
use mm_domain::profile::MediaServer;
use mm_domain::servers::ServerConnection;
use mm_providers::MediaServerClient;
use tokio::sync::Notify;
use tokio::task::{JoinSet, spawn_blocking};
use tokio::time::sleep;

use super::client;
use crate::app::Core;
use crate::jobs::Stop;
use crate::{App, Error, Reply, Result};

/// Changes nobody was told about yet.
///
/// shortcut: they are lost when the app ends, store them when the regular scans of the servers are not enough.
#[derive(Default)]
pub(crate) struct ServerRefresh {
    changed: Mutex<Changed>,
    news: Notify,
    /// Servers that did not take the last message. The user knows, so nothing is said again until they do.
    failed: Mutex<HashSet<MediaServer>>,
}

#[derive(Default)]
struct Changed {
    /// Folder of the library, and the folder in it that holds what changed.
    folders: BTreeSet<(PathBuf, PathBuf)>,
    last: Option<Instant>,
}

impl Core {
    /// To be called after a file or folder in a library was written, moved or put into the trash. `path` is relative to
    /// `root`, the folder of the library. Quick, so it can be called for each file.
    pub fn file_changed(&self, root: &Path, path: &Path) {
        let folder = path.parent().unwrap_or(Path::new(""));
        let mut changed = lock(&self.server_refresh.changed);
        changed.folders.insert((root.to_owned(), folder.to_owned()));
        changed.last = Some(Instant::now());
        drop(changed);
        self.server_refresh.news.notify_one();
    }
}

impl App {
    /// From now on the servers of the settings hear of changed files, as soon as no job works and nothing changed for
    /// `quiet`. To be called once.
    pub fn refresh_servers(&self, quiet: Duration) {
        let core = Arc::clone(&self.core);
        self.core.jobs.runtime().spawn(async move {
            loop {
                core.server_refresh.news.notified().await;
                while core.jobs.is_busy() || !core.server_refresh.is_quiet_for(quiet) {
                    sleep(quiet).await;
                }
                tell(&core).await;
            }
        });
    }

    /// Tells the servers of the settings at once, for who does not call [`Self::refresh_servers`].
    pub fn refresh_servers_now(&self) -> Reply<()> {
        let core = Arc::clone(&self.core);
        self.together(async move {
            tell(&core).await;
            Ok(())
        })
    }
}

impl ServerRefresh {
    fn is_quiet_for(&self, quiet: Duration) -> bool {
        lock(&self.changed).last.is_none_or(|last| last.elapsed() >= quiet)
    }
}

/// Each server is asked once; what does not arrive is not tried again.
async fn tell(core: &Arc<Core>) {
    let changed = std::mem::take(&mut *lock(&core.server_refresh.changed)).folders;
    if changed.is_empty() {
        return;
    }
    let worker = Arc::clone(core);
    let messages = match spawn_blocking(move || messages(&worker, changed)).await {
        Ok(Ok(messages)) => messages,
        Ok(Err(error)) => return tracing::error!(%error, "no media server can be told about changes"),
        Err(_) => return,
    };
    // Side by side, so that one that does not answer holds nobody up.
    let mut answers = JoinSet::new();
    for (server, message) in messages {
        answers.spawn(async move {
            let result = match message {
                Ok((client, folders)) => client.refresh(&folders).await.map_err(Error::from),
                Err(error) => Err(error),
            };
            (server, result)
        });
    }
    while let Some(answer) = answers.join_next().await {
        let Ok((server, result)) = answer else { continue };
        let Err(error) = result else {
            lock(&core.server_refresh.failed).remove(&server);
            continue;
        };
        tracing::warn!(%error, server = server.name(), "not told about changes");
        if lock(&core.server_refresh.failed).insert(server) {
            core.jobs.start_quietly(JobKind::ServerRefresh, move |_| Err(Stop::from_error(server.name(), &error)));
        }
    }
}

type Message = Result<(MediaServerClient, Vec<String>)>;

fn messages(core: &Core, changed: BTreeSet<(PathBuf, PathBuf)>) -> Result<Vec<(MediaServer, Message)>> {
    let mut servers = core.store.settings()?.servers;
    servers.retain(|_, connection| !connection.address.trim().is_empty());
    if servers.is_empty() {
        return Ok(Vec::new());
    }
    // A change knows the real folder of the library, the mapping the one the user chose, which can be a link to it.
    let chosen: HashMap<_, _> = core
        .store
        .libraries()?
        .into_iter()
        .flat_map(|library| library.roots)
        .filter_map(|root| Some((root.path.canonicalize().ok()?, root.path)))
        .collect();
    let as_chosen = |(root, folder)| (chosen.get(&root).cloned().unwrap_or(root), folder);
    let folders = to_look_at(changed.into_iter().map(as_chosen).collect());
    let message = |(server, connection): (MediaServer, ServerConnection)| {
        let there = folders.iter().map(|folder| connection.path_there(folder)).collect();
        (server, client(core, server, &connection).map(|client| (client, there)))
    };
    Ok(servers.into_iter().map(message).collect())
}

/// Whole paths without those that lie in another one. Of a folder that is gone, the one that held it changed.
fn to_look_at(changed: BTreeSet<(PathBuf, PathBuf)>) -> Vec<PathBuf> {
    let existing: BTreeSet<PathBuf> = changed
        .into_iter()
        .map(|(root, folder)| {
            let inside = folder.ancestors().find(|folder| root.join(folder).is_dir()).unwrap_or(Path::new(""));
            if inside.as_os_str().is_empty() { root } else { root.join(inside) }
        })
        .collect();
    let mut folders: Vec<PathBuf> = Vec::new();
    // Sorted by the parts of the paths, so what lies in a folder comes right after it.
    for folder in existing {
        if folders.last().is_none_or(|outer| !folder.starts_with(outer)) {
            folders.push(folder);
        }
    }
    folders
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_outermost_folders_that_exist_are_looked_at() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("Movies");
        for path in ["Up/extrafanart", "Heat", "Heat 2"] {
            std::fs::create_dir_all(root.join(path)).unwrap();
        }
        let look = |paths: &[&str]| {
            let changed = paths.iter().map(|path| (root.clone(), PathBuf::from(path))).collect();
            to_look_at(changed)
        };
        assert_eq!(look(&["Up/extrafanart", "Up", "Heat 2", "Heat"]), ["Heat", "Heat 2", "Up"].map(|p| root.join(p)));
        assert_eq!(look(&["Gone/Season 1", "Heat"]), [root.as_path()], "the library lost a folder");
        assert_eq!(
            to_look_at([(PathBuf::from("/no/such/drive"), PathBuf::from("Up"))].into()),
            [Path::new("/no/such/drive")]
        );
    }
}
