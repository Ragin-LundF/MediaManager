//! Compares the files of a plan with what the preview saw.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use mm_domain::files::MediaFile;
use mm_domain::ids::{ItemRef, RootId};
use mm_domain::jobs::ErrorCode;
use mm_domain::rename::{ConflictReason, ItemRename};
use mm_scan::modified_of;
use mm_store::Store;

use crate::error::io_code;

/// Why an item must not be renamed.
pub fn refusal(
    store: &Store,
    roots: &HashMap<RootId, PathBuf>,
    item: &ItemRename,
) -> mm_store::Result<Option<ErrorCode>> {
    if let Some(conflict) = item.conflicts.first() {
        return Ok(Some(match conflict.reason {
            ConflictReason::TargetExists | ConflictReason::DuplicateTarget => ErrorCode::TargetExists,
            ConflictReason::SourceMissing => ErrorCode::NotFound,
            ConflictReason::EmptyName
            | ConflictReason::PathTooLong
            | ConflictReason::OutsideRoot
            | ConflictReason::CannotMove => ErrorCode::InvalidPath,
        }));
    }
    let Some(root) = roots.get(&item.root_id) else { return Ok(Some(ErrorCode::NotFound)) };
    for owner in std::iter::once(&item.item).chain(&item.also) {
        let Some(files) = files_of(store, *owner)? else { return Ok(Some(ErrorCode::NotFound)) };
        for file in files.iter().filter(|file| !file.missing) {
            match fs::metadata(root.join(&file.path)) {
                Err(error) => return Ok(Some(io_code(&error))),
                // The size of a disc is that of all its files.
                Ok(now) if now.is_dir() => {}
                Ok(now) if (now.len(), modified_of(&now)) == (file.size, file.modified) => {}
                Ok(_) => return Ok(Some(ErrorCode::InvalidData)),
            }
        }
    }
    Ok(None)
}

fn files_of(store: &Store, item: ItemRef) -> mm_store::Result<Option<Vec<MediaFile>>> {
    Ok(match item {
        ItemRef::Movie(id) => store.movie(id)?.map(|movie| movie.files),
        ItemRef::Episode(id) => store.episode(id)?.map(|episode| episode.files),
        ItemRef::Show(id) => match store.show(id)? {
            Some(show) => {
                let seasons = store.seasons(id)?.into_iter().flat_map(|season| season.files);
                Some(show.files.into_iter().chain(seasons).collect())
            }
            None => None,
        },
        ItemRef::MovieSet(_) | ItemRef::Season(_) => None,
    })
}
