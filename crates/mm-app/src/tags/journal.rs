//! Each write is a folder in the app data with the old tags of its files, and a record that says how far it got.
//!
//! Not in the database: that can be replaced by an older backup, and then nothing would know about these any more.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use mm_domain::ids::{AlbumId, LibraryId, MediaFileId, RootId, Timestamp};
use mm_domain::music::TrackTags;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use time::OffsetDateTime;

const FOLDER: &str = "tag-backups";
const RECORD: &str = "run.json";

/// The name of the folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct TagRunId(pub i64);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    #[serde(skip)]
    pub id: TagRunId,
    pub time: Timestamp,
    pub library: LibraryId,
    pub album: AlbumId,
    pub title: String,
    pub artist: String,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Of the file with the old tags.
    pub number: u32,
    pub file: MediaFileId,
    pub root: RootId,
    pub root_path: PathBuf,
    /// Relative to the root, when it was written.
    pub path: PathBuf,
    /// What the file said before.
    pub before: TrackTags,
    pub state: State,
    /// The old tags are back.
    pub is_restored: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Something happens to the file, or did when the app ended. It may have lost its name.
    Open,
    /// The same, but the drive is there and has neither the file nor its copy. The user knows.
    Lost,
    Done,
}

impl Run {
    pub fn is_settled(&self) -> bool {
        self.entries.iter().all(|entry| entry.state == State::Done)
    }

    pub fn has_open(&self) -> bool {
        self.entries.iter().any(|entry| entry.state == State::Open)
    }

    pub fn backup(&self, data: &Path, entry: &Entry) -> PathBuf {
        folder_of(data, self.id).join(format!("{}.tags", entry.number))
    }

    /// Makes the folder for a new one, whose id is not taken yet.
    pub fn create(mut self, data: &Path) -> io::Result<Self> {
        fs::create_dir_all(data.join(FOLDER))?;
        let millis = OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000;
        self.id = TagRunId(i64::try_from(millis).unwrap_or_default());
        while let Err(error) = fs::create_dir(folder_of(data, self.id)) {
            if error.kind() != io::ErrorKind::AlreadyExists {
                return Err(error);
            }
            self.id.0 += 1;
        }
        sync_folder(&data.join(FOLDER))?;
        sync_folder(data)?;
        Ok(self)
    }

    /// When this returns, a crash cannot undo it.
    pub fn save(&self, data: &Path) -> io::Result<()> {
        let folder = folder_of(data, self.id);
        let file = NamedTempFile::new_in(&folder)?;
        serde_json::to_writer(&file, self)?;
        file.as_file().sync_all()?;
        file.persist(folder.join(RECORD))?;
        sync_folder(&folder)
    }

    pub fn load(data: &Path, id: TagRunId) -> io::Result<Self> {
        let run: Self = serde_json::from_slice(&fs::read(folder_of(data, id).join(RECORD))?)?;
        Ok(Self { id, ..run })
    }
}

/// Newest first.
pub fn ids(data: &Path) -> Vec<TagRunId> {
    let entries = fs::read_dir(data.join(FOLDER)).into_iter().flatten().flatten();
    let is_folder = |entry: &fs::DirEntry| entry.file_type().is_ok_and(|kind| kind.is_dir());
    let id = |name: &OsStr| name.to_str()?.parse().ok().map(TagRunId);
    let mut ids: Vec<_> = entries.filter(is_folder).filter_map(|entry| id(&entry.file_name())).collect();
    ids.sort_unstable_by(|a, b| b.cmp(a));
    ids
}

/// Whether there is nothing to get back: neither a record nor old tags.
pub fn is_bare(data: &Path, id: TagRunId) -> bool {
    let is_kept = |entry: io::Result<fs::DirEntry>| {
        entry.is_ok_and(|entry| entry.file_name() != RECORD && entry.path().extension() != Some(OsStr::new("tags")))
    };
    let folder = folder_of(data, id);
    !folder.join(RECORD).exists() && fs::read_dir(folder).is_ok_and(|mut entries| entries.all(is_kept))
}

pub fn remove(data: &Path, id: TagRunId) -> io::Result<()> {
    fs::remove_dir_all(folder_of(data, id))
}

/// Newest first, without those that cannot be read.
pub fn all(data: &Path) -> Vec<Run> {
    let load = |id| {
        Run::load(data, id).inspect_err(|error| tracing::warn!(%error, ?id, "the record of written tags is unreadable"))
    };
    ids(data).into_iter().filter_map(|id| load(id).ok()).collect()
}

pub fn has_unsettled(data: &Path) -> bool {
    all(data).iter().any(|run| !run.is_settled())
}

/// Of all files.
pub fn size(data: &Path) -> u64 {
    let files = ids(data).into_iter().flat_map(|id| fs::read_dir(folder_of(data, id)).into_iter().flatten().flatten());
    files.filter_map(|file| file.metadata().ok()).map(|metadata| metadata.len()).sum()
}

fn folder_of(data: &Path, id: TagRunId) -> PathBuf {
    data.join(FOLDER).join(id.0.to_string())
}

fn sync_folder(folder: &Path) -> io::Result<()> {
    // Windows opens no folders, and keeps their entries by itself.
    if cfg!(unix) { File::open(folder)?.sync_all() } else { Ok(()) }
}
