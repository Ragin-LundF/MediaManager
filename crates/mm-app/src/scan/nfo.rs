use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::Timestamp;
use mm_domain::jobs::ErrorCode;
use mm_domain::locks::LockedFields;
use mm_domain::metadata::UserState;
use mm_nfo::{NfoError, ReadNfo};
use time::{OffsetDateTime, UtcOffset};

use crate::error::io_code;

/// One byte more than `mm-nfo` accepts, so it can tell that the file is too large.
const MAX_BYTES: u64 = 4 * 1024 * 1024 + 1;

/// What is known about an NFO file after reading it.
pub struct Note {
    /// Relative to the root.
    pub path: PathBuf,
    /// It holds something that a rewrite would lose.
    pub damaged: bool,
    pub error: Option<ErrorCode>,
}

/// Reads the first usable of the NFO files that are new or changed outside the app. `candidates` are positions in
/// `files`, the most important first; `old` are the files the item had before.
pub fn read_changed<T>(
    root: &Path,
    files: &mut [MediaFile],
    candidates: &[usize],
    old: &[MediaFile],
    read: impl Fn(&[u8]) -> Result<ReadNfo<T>, NfoError>,
) -> (Option<T>, Vec<Note>) {
    let mut notes = Vec::new();
    for index in candidates {
        let file = &mut files[*index];
        let is_known =
            |old: &MediaFile| old.role == FileRole::Nfo && (old.size, old.modified) == (file.size, file.modified);
        if old.iter().any(is_known) {
            continue;
        }
        let mut note = Note { path: file.path.clone(), damaged: false, error: None };
        let nfo = match read_bytes(&root.join(&file.path)) {
            Ok(bytes) => match read(&bytes) {
                Ok(ReadNfo { nfo, damaged }) => {
                    note.damaged = damaged;
                    note.error = damaged.then_some(ErrorCode::InvalidData);
                    Some(nfo)
                }
                Err(error) => {
                    note.damaged = !bytes.trim_ascii().is_empty();
                    // The notes of a release group are often named like this. They are not wrong, just no metadata.
                    note.error = (error != NfoError::NotAnNfo).then_some(ErrorCode::InvalidData);
                    None
                }
            },
            Err(error) => {
                note.error = Some(io_code(&error));
                // The next scan takes it for changed and tries again.
                file.modified = Timestamp(0);
                None
            }
        };
        notes.push(note);
        if nfo.is_some() {
            return (nfo, notes);
        }
    }
    (None, notes)
}

/// What the first usable NFO file says, also when it did not change.
pub fn read_again<T>(
    root: &Path,
    files: &[MediaFile],
    candidates: &[usize],
    read: impl Fn(&[u8]) -> Result<ReadNfo<T>, NfoError>,
) -> Option<T> {
    let read = |index: &usize| read(&read_bytes(&root.join(&files[*index].path)).ok()?).ok();
    candidates.iter().find_map(read).map(|read| read.nfo)
}

pub fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(MAX_BYTES).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Positions of the NFO files for which `rank` gives a number, lowest first.
pub fn candidates(files: &[MediaFile], rank: impl Fn(&Path) -> Option<u8>) -> Vec<usize> {
    let nfos = files.iter().enumerate().filter(|(_, file)| file.role == FileRole::Nfo && !file.missing);
    let mut ranked: Vec<_> = nfos.filter_map(|(index, file)| Some((rank(&file.path)?, index))).collect();
    ranked.sort_unstable();
    ranked.into_iter().map(|(_, index)| index).collect()
}

/// Adds what the NFO knows about watching to what the user did in the app. Nothing gets lost.
pub fn merge_user(user: &mut UserState, nfo: UserState) {
    user.watched |= nfo.watched;
    user.play_count = user.play_count.max(nfo.play_count);
    user.last_played = user.last_played.max(nfo.last_played);
    user.rating = user.rating.or(nfo.rating);
    if user.note.is_none() {
        user.note = nfo.note;
    }
}

pub fn lock(locked: &mut LockedFields, nfo_is_locked: bool) {
    locked.all |= nfo_is_locked;
}

/// The offset of the time zone of this computer.
pub fn offset_at(time: OffsetDateTime) -> UtcOffset {
    UtcOffset::local_offset_at(time).unwrap_or(UtcOffset::UTC)
}
