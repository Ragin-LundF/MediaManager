//! Compares items with what the preview saw.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use mm_domain::files::MediaFile;
use mm_domain::ids::ItemRef;
use mm_domain::jobs::ErrorCode;
use mm_domain::rename::{ConflictReason, ItemRename};
use mm_files::FileError;
use mm_scan::modified_of;
use mm_store::Store;

/// Some items as the library has them now.
pub struct Now {
    pub files: Vec<MediaFile>,
    /// Stands for the files, wherever they are.
    pub stamp: u64,
    /// Stands for all that names are made of, wherever the files are.
    pub print: u64,
}

impl Now {
    /// `None` when one of them is gone.
    pub fn load<'a>(store: &Store, items: impl IntoIterator<Item = &'a ItemRef>) -> mm_store::Result<Option<Self>> {
        let mut now = Self { files: Vec::new(), stamp: 0, print: 0 };
        let mut print = DefaultHasher::new();
        for item in items {
            let Some((files, about)) = load(store, *item)? else { return Ok(None) };
            now.files.extend(files);
            about.hash(&mut print);
        }
        let mut stamp = DefaultHasher::new();
        for file in &now.files {
            (file.id, file.size, file.modified, file.missing).hash(&mut stamp);
        }
        now.stamp = stamp.finish();
        now.stamp.hash(&mut print);
        now.print = print.finish();
        Ok(Some(now))
    }
}

pub fn owners(item: &ItemRename) -> impl Iterator<Item = &ItemRef> {
    std::iter::once(&item.item).chain(&item.also)
}

/// Why an item of a preview must not be renamed. `fresh` is what a preview of now says about it.
pub fn refusal(item: &ItemRename, fresh: Option<&ItemRename>) -> Option<ErrorCode> {
    let conflicts = item.conflicts.iter().chain(fresh.iter().flat_map(|fresh| &fresh.conflicts));
    if let Some(conflict) = conflicts.map(|conflict| conflict.reason).next() {
        return Some(match conflict {
            ConflictReason::TargetExists | ConflictReason::DuplicateTarget => ErrorCode::TargetExists,
            ConflictReason::SourceMissing => ErrorCode::NotFound,
            ConflictReason::EmptyName
            | ConflictReason::PathTooLong
            | ConflictReason::OutsideRoot
            | ConflictReason::CannotMove
            | ConflictReason::NotOneAlbum
            | ConflictReason::MisleadingName
            | ConflictReason::LosesDisc
            | ConflictReason::Listed => ErrorCode::InvalidPath,
        });
    }
    (fresh != Some(item)).then_some(ErrorCode::Changed)
}

/// Whether the files are on the disk as the library knows them.
pub fn compare_with_disk(root: &Path, files: &[MediaFile]) -> Result<(), FileError> {
    for file in files.iter().filter(|file| !file.missing) {
        let now = fs::metadata(root.join(&file.path))?;
        // The size of a disc is that of all its files.
        if !now.is_dir() && (now.len(), modified_of(&now)) != (file.size, file.modified) {
            return Err(FileError::Changed);
        }
    }
    Ok(())
}

fn load(store: &Store, item: ItemRef) -> mm_store::Result<Option<(Vec<MediaFile>, String)>> {
    Ok(match item {
        ItemRef::Movie(id) => store.movie(id)?.map(|movie| {
            let about = format!("{:?}", (&movie.metadata, movie.set_id, &movie.edition, &movie.source));
            (movie.files, about)
        }),
        ItemRef::Episode(id) => {
            let Some(episode) = store.episode(id)? else { return Ok(None) };
            let show = store.show(episode.show_id)?.map(|show| (show.metadata, show.order));
            let about = format!("{:?}", (&episode.metadata, &episode.numbers, &episode.source, show));
            Some((episode.files, about))
        }
        ItemRef::Show(id) => match store.show(id)? {
            Some(mut show) => {
                show.files.extend(store.seasons(id)?.into_iter().flat_map(|season| season.files));
                Some((show.files, format!("{:?}", (&show.metadata, show.order))))
            }
            None => None,
        },
        ItemRef::Album(id) => {
            let Some(mut album) = store.album(id)? else { return Ok(None) };
            let mut tracks = store.tracks(id)?;
            let artist = store.artist(album.artist_id)?.map(|artist| artist.metadata.name);
            album.files.extend(tracks.iter_mut().flat_map(|track| std::mem::take(&mut track.files)));
            let about = format!("{:?}", (&album.metadata, &album.tag_problems, artist, tracks));
            Some((album.files, about))
        }
        ItemRef::Artist(id) => store.artist(id)?.map(|artist| (artist.files, artist.metadata.name)),
        ItemRef::MovieSet(_) | ItemRef::Season(_) | ItemRef::Track(_) => None,
    })
}
