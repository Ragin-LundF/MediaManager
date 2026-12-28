//! What a rename was planned from, as far as its journal tells.

use std::fs;
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, RootId};
use mm_domain::movies::Movie;
use mm_domain::rename::{JournaledOperation, RenameOperation};
use mm_naming::names::versions;
use mm_scan::modified_of;
use mm_store::FileBefore;

use super::run::folder_of;
use crate::items::videos;

/// Gives the files the names they have as far as the journal knows of the run.
pub fn follow(files: &mut [FileBefore], operations: &[JournaledOperation]) {
    for operation in operations.iter().filter(|operation| operation.done) {
        let RenameOperation::Move { from, to } = &operation.operation else { continue };
        for file in files.iter_mut().filter(|file| file.root_id == operation.root_id) {
            if let Ok(rest) = file.path.strip_prefix(from) {
                file.path = to.components().chain(rest.components()).collect();
            }
        }
    }
}

/// Whether what is at `path` now is what was there before the run. The library is no witness: a scan makes it agree with
/// the disk. Neither is a disc: nothing about its folder tells it from another one.
pub fn is_untouched(files: &[FileBefore], root_id: RootId, root: &Path, path: &Path) -> bool {
    let is_same = |file: &FileBefore| {
        let now = fs::metadata(root.join(&file.path));
        now.is_ok_and(|now| now.is_file() && (now.len(), modified_of(&now)) == (file.size, file.modified))
    };
    let mut here = files.iter().filter(|file| file.root_id == root_id && file.path.starts_with(path)).peekable();
    here.peek().is_some() && here.all(is_same)
}

/// The folder of a movie before a run of an older version, which did not write it down. `movie` has its old file names
/// again. `None` when the moves do not tell.
pub fn home_of(movie: &Movie, operations: &[JournaledOperation]) -> Option<PathBuf> {
    let item = ItemRef::Movie(movie.id);
    let sources: Vec<&Path> = operations
        .iter()
        .filter(|operation| operation.item == item || operation.also.contains(&item))
        .filter_map(|operation| match &operation.operation {
            RenameOperation::Move { from, .. } => Some(from.as_path()),
            _ => None,
        })
        .collect();
    let present: Vec<_> = videos(&movie.files).collect();
    let versions = versions(&present);
    let folder = |parts: &[&MediaFile]| folder_of(parts.iter().copied());
    // Only the NFO file of the kept movie comes along, or it is the first one that does.
    let nfos = || movie.files.iter().filter(|file| file.role == FileRole::Nfo && !file.missing);
    let nfo = sources.iter().find_map(|from| nfos().find(|file| file.path.starts_with(from)));
    let beside_nfo = nfo.and_then(|nfo| {
        let folders = versions.iter().filter_map(|parts| folder(parts));
        folders.filter(|folder| nfo.path.starts_with(folder)).max_by_key(|folder| folder.iter().count())
    });
    if beside_nfo.is_some() {
        return beside_nfo;
    }
    // The plan began with the files in the folder of the movie, unless they stayed there.
    let stayed =
        |parts: &Vec<&MediaFile>| !parts.iter().any(|part| sources.iter().any(|from| part.path.starts_with(from)));
    if versions.iter().any(|parts| stayed(parts) && folder(parts).as_ref() == Some(&movie.folder)) {
        return None;
    }
    let first = sources
        .iter()
        .find_map(|from| versions.iter().find(|parts| parts.iter().any(|part| part.path.starts_with(from))))?;
    folder(first)
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::{LibraryId, MediaFileId, MovieId, RenameOperationId, Timestamp};
    use mm_domain::locks::LockedFields;
    use mm_domain::metadata::UserState;
    use mm_domain::movies::{MovieLayout, MovieMetadata};

    use super::*;

    fn movie(folder: &str, files: &[&str]) -> Movie {
        let files = files.iter().zip(1..).map(|(path, id)| MediaFile {
            id: MediaFileId(id),
            root_id: RootId(1),
            path: path.into(),
            role: if path.ends_with("nfo") { FileRole::Nfo } else { FileRole::Video },
            size: 1,
            modified: Timestamp(1),
            part: None,
            version: Some(id.to_string()),
            missing: false,
            info: None,
        });
        Movie {
            id: MovieId(1),
            library_id: LibraryId(1),
            root_id: RootId(1),
            folder: folder.into(),
            layout: MovieLayout::OwnFolder,
            metadata: MovieMetadata::default(),
            locked: LockedFields::default(),
            user: UserState::default(),
            edition: None,
            source: None,
            set_id: None,
            added: Timestamp(1),
            original_filename: None,
            files: files.collect(),
        }
    }

    fn home(files: &[&str], moves: &[(&str, &str)]) -> Option<PathBuf> {
        let operations = moves.iter().zip(1..).map(|((from, to), id)| JournaledOperation {
            id: RenameOperationId(id),
            item: ItemRef::Movie(MovieId(1)),
            also: Vec::new(),
            root_id: RootId(1),
            operation: RenameOperation::Move { from: from.into(), to: to.into() },
            done: false,
            missing: false,
        });
        // It still has the folder that the rename gave it.
        home_of(&movie("Heat (1995)", files), &operations.collect::<Vec<_>>())
    }

    #[test]
    fn the_moves_tell_the_old_folder_of_a_merged_movie() {
        let videos = ["Heat (1995)/other.mkv", "heat.x/heat.mkv"];
        let into = ("heat.x/heat.mkv", "Heat (1995)/Heat (1995).mkv");
        let beside = ("Heat (1995)/other.mkv", "Heat (1995)/Heat (1995) - b.mkv");
        assert_eq!(home(&videos, &[into, beside]), Some("heat.x".into()), "the movie came to its version");
        let from = ("heat.x/heat.mkv", "Heat (1995)/Heat (1995) - b.mkv");
        assert_eq!(home(&videos, &[beside, from]), Some("Heat (1995)".into()), "the version came to the movie");
        assert_eq!(home(&videos, &[from]), None, "either of them can have been first");
        let with_nfo = [videos[0], videos[1], "heat.x/heat.nfo"];
        let nfo = ("heat.x/heat.nfo", "Heat (1995)/Heat (1995).nfo");
        assert_eq!(home(&with_nfo, &[from, nfo]), Some("heat.x".into()), "only the NFO file of the movie moves");
    }

    #[test]
    fn known_files_follow_the_moves_that_ran() {
        let file = |path: &str| FileBefore { root_id: RootId(1), path: path.into(), size: 1, modified: Timestamp(1) };
        let step = |from: &str, to: &str, done| JournaledOperation {
            id: RenameOperationId(1),
            item: ItemRef::Movie(MovieId(1)),
            also: Vec::new(),
            root_id: RootId(1),
            operation: RenameOperation::Move { from: from.into(), to: to.into() },
            done,
            missing: false,
        };
        let mut files = [file("dark/a.mkv"), file("dark/b.mkv"), file("darker/a.mkv")];
        follow(&mut files, &[step("dark", "Dark", true), step("Dark/a.mkv", "Dark/tmp", false)]);
        assert_eq!(files, [file("Dark/a.mkv"), file("Dark/b.mkv"), file("darker/a.mkv")]);
    }
}
