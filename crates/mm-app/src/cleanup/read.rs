//! Reads folders as they are, with everything in them. In doubt a file is [`Type::Unknown`] and a folder is closed.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{self, DirEntry, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use mm_domain::artwork::ArtworkKind;
use mm_domain::files::FileRole;
use mm_domain::library::LibraryKind;
use mm_files::volume;
use mm_naming::path_key;
use mm_parser::classify;
use mm_scan::{is_disc_folder, is_ignore_marker, is_ignored, is_ignored_folder};
use rayon::prelude::*;

use super::known::Known;
use crate::rename::{is_disc_file, is_more_video};

/// Resource forks of macOS can hold real data. The usual ones have 4 KB.
const MOST_FORK: u64 = 64 * 1024;
/// How names of what a NAS writes for itself start.
const INDEXED: [&str; 4] = ["SYNO", "default", "s100", "s800"];

/// Hidden folders that nobody keeps files of his own in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hidden {
    /// `.actors`, with images that this app and Kodi write.
    Actors,
    /// `@eaDir` of Synology and `.@__thumb` of QNAP.
    Index,
}

impl Hidden {
    fn of(name: &str) -> Option<Self> {
        match name {
            ".actors" => Some(Self::Actors),
            "@eaDir" | ".@__thumb" => Some(Self::Index),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    /// Written by a system for itself.
    System,
    Nfo,
    Image,
    Subtitle,
    Video,
    Unknown,
    /// A link, or something else that is no file.
    NoFile,
}

pub struct File {
    /// Relative to the root.
    pub path: PathBuf,
    /// Empty when it is not Unicode.
    pub name: String,
    pub kind: Type,
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// Changed or copied to here lately, or it has a time in the future.
    pub is_new: bool,
}

pub struct Folder {
    pub path: PathBuf,
    pub name: String,
    pub hidden: Option<Hidden>,
    /// Nothing in it may go, and nothing around it as a whole.
    pub is_closed: bool,
    pub is_new: bool,
    pub modified: Option<SystemTime>,
    pub files: Vec<File>,
    pub folders: Vec<Folder>,
}

pub struct Reader<'a> {
    /// With all links resolved.
    pub root: &'a Path,
    pub volume: u64,
    pub kind: LibraryKind,
    /// As in the settings of the scan.
    pub skipped: &'a [String],
    pub known: &'a Known,
    /// What changed after this is new.
    pub limit: SystemTime,
    pub is_cancelled: &'a (dyn Fn() -> bool + Sync),
    /// Folders that were read.
    pub count: &'a AtomicUsize,
    /// Where the links on the way lead.
    pub links: Mutex<BTreeSet<String>>,
}

impl Reader<'_> {
    pub fn key(&self, path: &Path) -> String {
        path_key(&self.root.join(path))
    }

    /// `only`: of the folders in it, just this one is read. The others count as closed.
    pub fn read(&self, path: &Path, hidden: Option<Hidden>, only: Option<&OsStr>) -> Folder {
        let mut folder = Self::unread(path.to_owned(), hidden);
        if (self.is_cancelled)() {
            return folder;
        }
        if let Err(error) = self.fill(&mut folder, only) {
            tracing::warn!(%error, path = %path.display(), "cannot be read, so it stays");
            folder.is_closed = true;
        }
        folder
    }

    fn unread(path: PathBuf, hidden: Option<Hidden>) -> Folder {
        let name = path.file_name().and_then(OsStr::to_str).unwrap_or_default().to_owned();
        let (files, folders) = (Vec::new(), Vec::new());
        Folder { path, name, hidden, is_closed: true, is_new: true, modified: None, files, folders }
    }

    fn fill(&self, folder: &mut Folder, only: Option<&OsStr>) -> io::Result<()> {
        let place = self.root.join(&folder.path);
        let found = fs::symlink_metadata(&place)?;
        let is_root = folder.path.as_os_str().is_empty();
        // Another drive: when it is away, only an empty folder is left of it.
        if !found.is_dir() || volume(&found) != self.volume || !is_root && self.is_kept(folder) {
            return Ok(());
        }
        (folder.is_new, folder.modified) = (self.is_new(&found, true), found.modified().ok());
        let entries: Vec<DirEntry> = fs::read_dir(&place)?.collect::<io::Result<_>>()?;
        self.count.fetch_add(1, Ordering::Relaxed);
        let is_named =
            |test: &dyn Fn(&str) -> bool| entries.iter().any(|entry| entry.file_name().to_str().is_some_and(test));
        if is_named(&|name| is_ignore_marker(name) || is_disc_folder(name) || is_disc_file(name)) {
            return Ok(());
        }
        let mut folders = Vec::new();
        for entry in entries {
            let (path, kind) = (folder.path.join(entry.file_name()), entry.file_type()?);
            if kind.is_dir() {
                folders.push(path);
            } else {
                let file = self.file(path, &entry, folder.hidden)?;
                folder.files.push(file);
            }
        }
        let read = |path: &PathBuf| {
            let own = path.file_name().and_then(OsStr::to_str).and_then(Hidden::of);
            let hidden = folder.hidden.or(own);
            let is_read = only.is_none_or(|only| path.file_name() == Some(only));
            if is_read { self.read(path, hidden, None) } else { Self::unread(path.clone(), hidden) }
        };
        folder.folders = folders.par_iter().map(read).collect();
        folder.files.sort_by(|a, b| a.path.cmp(&b.path));
        folder.folders.sort_by(|a, b| a.path.cmp(&b.path));
        let is_empty = folder.folders.is_empty() && folder.files.iter().all(|file| file.kind == Type::System);
        // The library knows files here: perhaps they are only out of reach.
        folder.is_closed = is_empty && self.known.at_or_below(&self.key(&folder.path)).next().is_some();
        Ok(())
    }

    /// Whether the scan does not look into the folder, or it belongs to somebody else.
    fn is_kept(&self, folder: &Folder) -> bool {
        let is_skipped = |name: &String| path_key(Path::new(name)) == path_key(Path::new(&folder.name));
        folder.name.is_empty()
            || folder.hidden.is_none() && is_ignored_folder(&folder.name)
            || self.skipped.iter().any(is_skipped)
            || self.known.is_fixed(&self.key(&folder.path))
    }

    fn file(&self, path: PathBuf, entry: &DirEntry, hidden: Option<Hidden>) -> io::Result<File> {
        let found = entry.metadata()?;
        let name = entry.file_name().into_string().unwrap_or_default();
        let kind = if found.is_symlink() {
            // One that leads nowhere uses nothing.
            if let Ok(target) = entry.path().canonicalize() {
                self.links.lock().unwrap_or_else(PoisonError::into_inner).insert(path_key(&target));
            }
            Type::NoFile
        } else if found.is_file() {
            type_of(&name, found.len(), hidden)
        } else {
            Type::NoFile
        };
        let (size, modified, is_new) = (found.len(), found.modified().ok(), self.is_new(&found, false));
        Ok(File { path, name, kind, size, modified, is_new })
    }

    /// A copy can bring an old time along, so the time it came here counts as well. The time of a folder changes when
    /// something is taken away from it, so there only the other one counts.
    fn is_new(&self, found: &Metadata, is_folder: bool) -> bool {
        let modified = if is_folder { None } else { Some(found.modified()) };
        modified.is_some_and(|time| time.map_or(true, |time| time > self.limit))
            || found.created().is_ok_and(|time| time > self.limit)
    }
}

fn type_of(name: &str, size: u64, hidden: Option<Hidden>) -> Type {
    let is_fork = name.starts_with("._") && size <= MOST_FORK;
    if is_fork || [".DS_Store", "Thumbs.db", "desktop.ini"].iter().any(|known| name.eq_ignore_ascii_case(known)) {
        return Type::System;
    }
    if is_ignored(name) {
        return Type::Unknown;
    }
    let extension = name.rsplit_once('.').map_or_default(|(_, extension)| extension.to_ascii_lowercase());
    let role = |stem: &str| classify(&format!("{stem}.{extension}"), LibraryKind::Movies);
    let kind = match role("x") {
        FileRole::Video => Type::Video,
        _ if is_more_video(name) => Type::Video,
        FileRole::Nfo => Type::Nfo,
        FileRole::Subtitle(_) => Type::Subtitle,
        _ if extension == "idx" => Type::Subtitle,
        _ if role("poster") == FileRole::Artwork(ArtworkKind::Poster) => Type::Image,
        _ => Type::Unknown,
    };
    match hidden {
        None => kind,
        Some(Hidden::Actors) => {
            if kind == Type::Image {
                kind
            } else {
                Type::Unknown
            }
        }
        Some(Hidden::Index) => {
            let is_of_index = name.contains("@Syno") || INDEXED.iter().any(|start| name.starts_with(start));
            let is_free = kind == Type::Image || kind == Type::Unknown && role("x") == FileRole::Other;
            let is_index = is_free && is_of_index;
            if is_index { Type::System } else { Type::Unknown }
        }
    }
}
