//! What the libraries take, and how full their drives are.

use std::io::ErrorKind;
use std::path::Path;
use std::thread;

use mm_domain::library::LibraryRoot;
use mm_files::{DriveSpace, drive_space};
use mm_store::StoredFiles;
use tokio::sync::oneshot;

use crate::{App, Reply};

/// How full the drive of a library folder is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderSpace {
    Known(DriveSpace),
    NotConnected,
    /// The drive does not tell.
    NoAnswer,
}

impl App {
    /// What the videos of each library take, and the tracks of those with music, as of the last scan.
    pub fn stored_files(&self) -> Reply<Vec<StoredFiles>> {
        self.run(|core| Ok(core.store.stored_files()?))
    }

    /// Asks the drive of a library folder. A drive that hangs answers late or never: whoever waits sets the limit, and
    /// asks no second time meanwhile, as every question holds a thread of its own. The app quits without the answer.
    pub fn folder_space(&self, root: LibraryRoot) -> impl Future<Output = FolderSpace> + Send + use<> {
        let offline = self.offline_roots();
        async move {
            // An empty folder can stay where the drive was; its space would be that of the disk of the system.
            if offline.await.is_ok_and(|offline| offline.contains(&root.id)) {
                return FolderSpace::NotConnected;
            }
            let (sender, receiver) = oneshot::channel();
            thread::spawn(move || {
                // Nobody waits after the page is closed.
                let _ = sender.send(look(&root.path));
            });
            receiver.await.unwrap_or(FolderSpace::NoAnswer)
        }
    }
}

fn look(path: &Path) -> FolderSpace {
    match drive_space(path) {
        Ok(space) => FolderSpace::Known(space),
        Err(error) if error.kind() == ErrorKind::NotFound => FolderSpace::NotConnected,
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "the drive does not tell its space");
            FolderSpace::NoAnswer
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_of_one_drive_are_known_by_it() {
        let folder = tempfile::tempdir().unwrap();
        let [one, other] = ["one", "other"].map(|name| folder.path().join(name));
        std::fs::create_dir(&one).unwrap();
        std::fs::create_dir(&other).unwrap();
        let drive = |path: &Path| match look(path) {
            FolderSpace::Known(space) => space.drive,
            space => panic!("{space:?}"),
        };
        assert_eq!(drive(&one), drive(&other));
        assert_eq!(look(&folder.path().join("gone")), FolderSpace::NotConnected);
    }
}
