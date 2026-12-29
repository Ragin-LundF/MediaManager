//! Builds folders of empty files and scans them.
#![allow(dead_code, clippy::unwrap_used)] // Every test file uses another part; the lint's test exemption misses helpers.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use mm_domain::files::{FileRole, KnownFile, KnownFolder};
use mm_domain::ids::{MediaFileId, RootId};
use mm_domain::library::{LibraryKind, LibraryRoot};
use mm_scan::{MovieGroup, RootScan, ScanError, ScanRequest, ScannedFile, ShowGroup, scan_root};
use tempfile::TempDir;

pub struct Library {
    _temp: TempDir,
    pub kind: LibraryKind,
    pub root: LibraryRoot,
}

impl Library {
    pub fn new(kind: LibraryKind, files: &[&str]) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("root");
        fs::create_dir(&path).unwrap();
        let library = Self { _temp: temp, kind, root: LibraryRoot { id: RootId(1), path } };
        for file in files {
            library.write(file, "");
        }
        library
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.root.path.join(relative)
    }

    pub fn write(&self, relative: &str, content: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    pub fn try_scan(&self, known: &[KnownFile]) -> Result<RootScan, ScanError> {
        self.try_scan_with(known, &[])
    }

    fn try_scan_with(&self, known: &[KnownFile], folders: &[KnownFolder]) -> Result<RootScan, ScanError> {
        let (kind, root) = (self.kind, &self.root);
        let request = ScanRequest { kind, root, known, folders, bad_words: &[], skipped_folders: &[], only: None };
        scan_root(&request, &AtomicBool::new(false), &|_| {})
    }

    pub fn scan_with(&self, known: &[KnownFile], folders: &[KnownFolder]) -> RootScan {
        self.try_scan_with(known, folders).unwrap()
    }

    pub fn scan(&self, known: &[KnownFile]) -> RootScan {
        self.try_scan(known).unwrap()
    }
}

pub fn all_files(scan: &RootScan) -> Vec<&ScannedFile> {
    let movies = scan.movies.iter().flat_map(|movie| &movie.files);
    let shows = scan.shows.iter().flat_map(|show| {
        let seasons = show.seasons.iter().flat_map(|season| &season.files);
        show.files.iter().chain(seasons).chain(show.episodes.iter().flat_map(|episode| &episode.files))
    });
    movies.chain(shows).collect()
}

/// What the library remembers after it stored a scan.
pub fn remember(scan: &RootScan) -> Vec<KnownFile> {
    (1..)
        .zip(all_files(scan))
        .map(|(id, file)| KnownFile {
            id: MediaFileId(id),
            root_id: RootId(1),
            path: file.path.clone(),
            role: file.role.clone(),
            size: file.size,
            modified: file.modified,
            missing: false,
            owners: Vec::new(),
        })
        .collect()
}

pub fn id_of(known: &[KnownFile], path: &str) -> MediaFileId {
    known.iter().find(|file| file.path == Path::new(path)).unwrap().id
}

/// Titles with the names of their videos, sorted.
pub fn movies(scan: &RootScan) -> Vec<(&str, Vec<&str>)> {
    let mut movies: Vec<_> =
        scan.movies.iter().map(|movie| (movie.parsed.title.as_str(), videos(&movie.files))).collect();
    movies.sort();
    movies
}

pub fn videos(files: &[ScannedFile]) -> Vec<&str> {
    let videos = files.iter().filter(|file| file.role == FileRole::Video);
    videos.map(|file| file.path.file_name().unwrap().to_str().unwrap()).collect()
}

pub fn movie<'a>(scan: &'a RootScan, title: &str) -> &'a MovieGroup {
    scan.movies.iter().find(|movie| movie.parsed.title == title).unwrap()
}

pub fn show<'a>(scan: &'a RootScan, folder: &str) -> &'a ShowGroup {
    scan.shows.iter().find(|show| show.folder == Path::new(folder)).unwrap()
}

pub fn role<'a>(files: &'a [ScannedFile], path: &str) -> &'a FileRole {
    &files.iter().find(|file| file.path == Path::new(path)).unwrap().role
}
