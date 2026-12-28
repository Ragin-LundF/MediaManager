//! What is in the cache folder. The files are the truth; their time tells when they were used.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const TEMP_PREFIX: &str = ".tmp-";

/// Writing down each use would cost more than it helps.
const USE_PRECISION: Duration = Duration::from_hours(12);

/// What a file needs on the disk besides its content.
const FILE_OVERHEAD: u64 = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub source: u64,
    pub width: u32,
}

impl Key {
    pub fn path(self, folder: &Path, kind: FileKind) -> PathBuf {
        let name = format!("{:016x}-{}.{}", self.source, self.width, kind.extension());
        folder.join(&name[..2]).join(name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Jpeg,
    Png,
    /// An empty file: the source is no usable image.
    Unusable,
}

impl FileKind {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Unusable => "bad",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    kind: FileKind,
    size: u64,
    used: SystemTime,
    /// The time of the file.
    noted: SystemTime,
}

#[derive(Debug, Default)]
pub struct Index {
    entries: HashMap<Key, Entry>,
    total: u64,
}

impl Index {
    /// Removes what an earlier run left unfinished.
    pub fn read(folder: &Path) -> io::Result<Self> {
        let mut index = Self::default();
        for part in fs::read_dir(folder)? {
            let part = part?;
            if !part.file_type()?.is_dir() {
                continue;
            }
            for file in fs::read_dir(part.path())? {
                let file = file?;
                let (path, metadata) = (file.path(), file.metadata()?);
                match parse(&path) {
                    Some((key, kind)) if metadata.len() > 0 || kind == FileKind::Unusable => {
                        let used = metadata.modified()?;
                        index.insert(key, Entry { kind, size: metadata.len() + FILE_OVERHEAD, used, noted: used });
                    }
                    Some(_) => fs::remove_file(path)?,
                    None if file.file_name().to_string_lossy().starts_with(TEMP_PREFIX) => fs::remove_file(path)?,
                    None => {}
                }
            }
        }
        Ok(index)
    }

    pub fn add(&mut self, key: Key, kind: FileKind, size: u64) {
        let now = SystemTime::now();
        self.insert(key, Entry { kind, size: size + FILE_OVERHEAD, used: now, noted: now });
    }

    /// `None` as well when somebody removed the file.
    pub fn use_entry(&mut self, folder: &Path, key: Key) -> Option<(FileKind, PathBuf)> {
        let entry = self.entries.get_mut(&key)?;
        let path = key.path(folder, entry.kind);
        if !path.exists() {
            self.remove(key);
            return None;
        }
        entry.used = SystemTime::now();
        if entry.used.duration_since(entry.noted).is_ok_and(|age| age > USE_PRECISION) {
            entry.noted = entry.used;
            if let Err(error) = File::options().write(true).open(&path).and_then(|file| file.set_modified(entry.used)) {
                tracing::debug!(%error, "use of a thumbnail not noted");
            }
        }
        Some((entry.kind, path))
    }

    /// Takes the least recently used entries out until there is some room below the limit.
    pub fn take_oldest(&mut self, max_bytes: u64) -> Vec<(Key, FileKind)> {
        if self.total <= max_bytes {
            return Vec::new();
        }
        let mut by_use: Vec<_> = self.entries.iter().map(|(key, entry)| (entry.used, *key, entry.kind)).collect();
        by_use.sort_unstable_by_key(|(used, ..)| *used);
        let goal = max_bytes / 10 * 9;
        let mut taken = Vec::new();
        for (_, key, kind) in by_use {
            if self.total <= goal {
                break;
            }
            self.remove(key);
            taken.push((key, kind));
        }
        taken
    }

    fn insert(&mut self, key: Key, entry: Entry) {
        self.remove(key);
        self.total += entry.size;
        self.entries.insert(key, entry);
    }

    fn remove(&mut self, key: Key) {
        if let Some(entry) = self.entries.remove(&key) {
            self.total -= entry.size;
        }
    }
}

fn parse(path: &Path) -> Option<(Key, FileKind)> {
    let kind = match path.extension()?.to_str()? {
        "jpg" => FileKind::Jpeg,
        "png" => FileKind::Png,
        "bad" => FileKind::Unusable,
        _ => return None,
    };
    let (source, width) = path.file_stem()?.to_str()?.split_once('-')?;
    Some((Key { source: u64::from_str_radix(source, 16).ok()?, width: width.parse().ok()? }, kind))
}
