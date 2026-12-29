//! Files that were written after a rename: its journal does not know them, so an undo has to bring them along.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{RootId, Timestamp};
use mm_domain::rename::{JournaledOperation, RenameOperation};
use mm_files::LibraryRoot;

use crate::FileChangeKind;
use crate::app::Core;
use crate::items::others_in;

pub struct Undone<'a> {
    pub root: &'a LibraryRoot,
    pub root_id: RootId,
    pub is_album: bool,
    /// When the files got the names they lose now.
    pub renamed: Timestamp,
    pub operations: &'a [JournaledOperation],
    /// Files of the item, before and after the undo.
    pub before: &'a [MediaFile],
    pub now: &'a [MediaFile],
}

/// Where a video or track was after the rename, and where it is again.
struct Way<'a> {
    from: &'a Path,
    to: &'a Path,
}

impl Undone<'_> {
    /// Gives newer files the place and name that go with their video. Returns whether some stayed, because it is not
    /// clear where they belong or something is there already.
    pub fn bring_along(&self, core: &Core) -> mm_store::Result<bool> {
        let ways: Vec<Way> = self
            .before
            .iter()
            .filter(|old| self.is_main(old))
            .filter_map(|old| {
                let new = self.now.iter().find(|new| new.id == old.id && new.path != old.path)?;
                Some(Way { from: &old.path, to: &new.path })
            })
            .collect();
        let mut has_left = false;
        let mut seen = HashSet::new();
        // The journal gave those their old names already, which can be the new ones of others.
        let is_back = |file: &MediaFile| {
            self.before.iter().any(|old| old.id == file.id && old.path.file_name() != file.path.file_name())
        };
        for file in self.now.iter().filter(|file| !self.is_main(file) && !file.missing && !is_back(file)) {
            if !seen.insert(&file.path) {
                continue;
            }
            match self.target(file, &ways) {
                Some(Ok(target)) => match self.move_file(&file.path, &target) {
                    Ok(()) => {
                        core.note_file(self.root.path(), &target, FileChangeKind::Moved(file.path.clone()));
                        core.store.move_file(self.root_id, &file.path, &target)?;
                    }
                    Err(error) => {
                        tracing::warn!(%error, path = %file.path.display(), "stays under its new name");
                        has_left = true;
                    }
                },
                Some(Err(())) => has_left = true,
                None => {}
            }
        }
        // The undo kept them for these files.
        for operation in self.operations.iter().rev().filter(|operation| operation.done) {
            if let RenameOperation::CreateFolder { path } = &operation.operation
                && let Err(error) = self.root.remove_empty_folder(path)
            {
                tracing::debug!(%error, "folder kept");
            }
        }
        Ok(has_left)
    }

    /// Whether others follow it: a movie can have audio files beside its video, an album has nothing else.
    fn is_main(&self, file: &MediaFile) -> bool {
        file.role == if self.is_album { FileRole::Audio } else { FileRole::Video }
    }

    fn move_file(&self, from: &Path, to: &Path) -> Result<(), mm_files::FileError> {
        self.root.create_folders(folder_of(to))?;
        self.root.rename(from, to)
    }

    /// `None` when the file is where it belongs, an error when that is not clear.
    fn target(&self, file: &MediaFile, ways: &[Way]) -> Option<Result<PathBuf, ()>> {
        let is_new = file.modified >= self.renamed;
        let name = file.path.file_name()?.to_str()?;
        for way in ways {
            let (new_stem, old_stem) = (way.from.file_stem()?.to_str()?, way.to.file_stem()?.to_str()?);
            let is_beside = [way.from, way.to].map(folder_of).contains(&folder_of(&file.path));
            // Of `Up` and `Up (2009)`, the longer one says more.
            let is_named = |stem: &str| rest_after(name, stem).is_some();
            if is_beside && is_named(new_stem) && !(is_named(old_stem) && old_stem.len() >= new_stem.len()) {
                let target = folder_of(way.to).join(format!("{old_stem}{}", rest_after(name, new_stem)?));
                let is_there = target == file.path;
                return (!is_there).then_some(if is_new { Ok(target) } else { Err(()) });
            }
        }
        let has_video = |folder: &Path| self.now.iter().any(|now| self.is_main(now) && folder_of(&now.path) == folder);
        let is_left = |way: &&Way| {
            let (from, to) = (folder_of(way.from), folder_of(way.to));
            // It belongs to another version that is still there.
            from != to
                && !has_video(from)
                && file.path.starts_with(from)
                && !(to.starts_with(from) && file.path.starts_with(to))
        };
        let way = ways.iter().find(is_left)?;
        let folder = folder_of(way.to);
        // A name like `poster.jpg` only works for a movie that is alone in its folder.
        let is_alone = !folder.as_os_str().is_empty()
            && others_in(self.root, folder, self.now).is_ok_and(|others| others.is_empty());
        let rest = file.path.strip_prefix(folder_of(way.from)).ok()?;
        Some(if is_new && is_alone { Ok(folder.join(rest)) } else { Err(()) })
    }
}

fn folder_of(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new(OsStr::new("")))
}

/// `-poster.jpg` of `Up-poster.jpg`, but nothing of `Upside.jpg`.
fn rest_after<'a>(name: &'a str, stem: &str) -> Option<&'a str> {
    name.strip_prefix(stem).filter(|rest| rest.starts_with(['.', '-', '_', ' ']))
}
