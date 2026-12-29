//! Reads the tags of new and changed files.

use std::collections::{HashMap, HashSet};

use mm_domain::ids::{AlbumId, ItemRef, Timestamp, TrackId};
use mm_domain::jobs::{ErrorCode, ItemError};
use mm_domain::music::{Track, TrackTags};
use mm_probe::{TagError, read_tags};
use mm_scan::{AlbumGroup, FileChange, ScannedFile, TrackGroup};
use rayon::prelude::*;

use super::track_id;
use crate::error::io_code;
use crate::jobs::Stop;
use crate::scan::{Import, files};

/// On a network drive the time goes into waiting, not into computing.
const THREADS: usize = 16;

pub struct Reader(Option<rayon::ThreadPool>);

impl Reader {
    pub fn new() -> Self {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(THREADS).build();
        Self(pool.inspect_err(|error| tracing::warn!(%error, "no threads for reading tags")).ok())
    }

    pub fn run<T: Send>(&self, work: impl FnOnce() -> T + Send) -> T {
        match &self.0 {
            Some(pool) => pool.install(work),
            None => work(),
        }
    }
}

/// The tracks of each group with tags and technical data; without disc, number and title.
///
/// # Errors
/// When the drive went away: what cannot be read then says nothing about the albums.
pub fn read(
    import: &Import,
    reader: &Reader,
    groups: &[AlbumGroup],
    albums: &[Option<AlbumId>],
) -> Result<Vec<Vec<Track>>, Stop> {
    let mut wanted = Vec::new();
    let mut taken = HashSet::new();
    for (group, album) in groups.iter().zip(albums) {
        let mut stored = Stored::load(import, *album)?;
        let mut tracks = Vec::with_capacity(group.tracks.len());
        for track in &group.tracks {
            let id = owner(import, &track.audio).filter(|id| taken.insert(*id));
            tracks.push((track, id.map(|id| stored.take(import, id)).transpose()?.flatten()));
        }
        wanted.push(tracks);
    }
    let read = reader.run(|| {
        wanted
            .into_par_iter()
            .map(|tracks| {
                tracks.into_par_iter().map(|(found, old)| track(import, found, old)).collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<Vec<_>, Stop>>()
    })?;
    // In the order of the tracks, not in that of the threads.
    let mut tracks = Vec::with_capacity(read.len());
    for read in read {
        tracks.push(
            read.into_iter()
                .map(|(track, error)| {
                    if let Some(error) = error {
                        import.job.report(error);
                    }
                    track
                })
                .collect(),
        );
    }
    Ok(tracks)
}

/// Tracks of the album a group became, and single ones that were in another.
struct Stored(HashMap<TrackId, Track>);

impl Stored {
    fn load(import: &Import, album: Option<AlbumId>) -> mm_store::Result<Self> {
        let tracks = album.map(|album| import.core.store.tracks(album)).transpose()?.unwrap_or_default();
        Ok(Self(tracks.into_iter().map(|track| (track.id, track)).collect()))
    }

    fn take(&mut self, import: &Import, id: TrackId) -> mm_store::Result<Option<Track>> {
        match self.0.remove(&id) {
            Some(track) => Ok(Some(track)),
            None => import.core.store.track(id),
        }
    }
}

/// The track that has the file, or that lost one like it.
fn owner(import: &Import, audio: &ScannedFile) -> Option<TrackId> {
    let owners: &[ItemRef] = match audio.change {
        FileChange::New => import.index.former_owners(audio),
        FileChange::Changed(_) | FileChange::Unchanged(_) => import.index.owners(audio),
    };
    owners.iter().find_map(track_id)
}

fn track(import: &Import, found: &TrackGroup, old: Option<Track>) -> Result<(Track, Option<ItemError>), Stop> {
    import.job.check()?;
    let files: Vec<_> = found.files().cloned().collect();
    let old_files = old.as_ref().map_or(&[][..], |old| &old.files);
    let audio = &found.audio;
    let is_same = old_files.iter().any(|old| (old.size, old.modified) == (audio.size, audio.modified));
    let mut track = Track {
        id: old.as_ref().map_or(TrackId::NEW, |old| old.id),
        album_id: None,
        root_id: import.root.id,
        disc: None,
        number: None,
        title: String::new(),
        tags: TrackTags::default(),
        audio: None,
        files: files::merge(&files, old_files, import.root.id, &import.index, false),
    };
    let path = import.root.path.join(&audio.path);
    let (code, old) = match old {
        Some(old) if is_same => (None, Some(old)),
        old => match read_tags(&path, import.job.cancel_flag()) {
            Ok((tags, format)) => {
                (track.tags, track.audio) = (tags, Some(format));
                return Ok((track, None));
            }
            Err(TagError::Unsupported) => (None, None),
            Err(TagError::Damaged(reason)) => {
                // A cancelled read ends like one of a damaged file.
                import.job.check()?;
                tracing::info!(path = %path.display(), reason, "a damaged audio file");
                (Some(ErrorCode::InvalidData), None)
            }
            Err(TagError::Io(error)) => {
                if mm_scan::looks_empty(&import.root.path, import.library.kind).unwrap_or(true) {
                    return Err(Stop::failed(import.root.path.display().to_string(), io_code(&error)));
                }
                // The next scan takes it for changed and tries again.
                track
                    .files
                    .iter_mut()
                    .filter(|file| file.path == audio.path)
                    .for_each(|file| file.modified = Timestamp(0));
                (Some(io_code(&error)), old)
            }
        },
    };
    if let Some(old) = old {
        (track.tags, track.audio) = (old.tags, old.audio);
    }
    let error = code.map(|code| ItemError { item: None, label: audio.path.display().to_string(), code });
    Ok((track, error))
}
