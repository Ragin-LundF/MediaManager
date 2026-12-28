//! The folder tree a walk returns.

use std::path::PathBuf;

use mm_domain::files::FileRole;
use mm_domain::ids::Timestamp;
use mm_domain::library::LibraryKind;
use mm_parser::classify;

use crate::result::{FileChange, ScannedFile};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disc {
    No,
    /// The video of a disc: the folder `VIDEO_TS`, or `VIDEO_TS.IFO` when its files lie loose. It has no name of its own.
    Main,
    /// Another file of a loose disc.
    Part,
}

#[derive(Debug)]
pub struct File {
    /// Relative to the root.
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub modified: Timestamp,
    pub change: FileChange,
    pub disc: Disc,
}

#[derive(Debug, Default)]
pub struct Folder {
    /// Relative to the root; empty for the root.
    pub path: PathBuf,
    pub name: String,
    /// Both sorted by name.
    pub files: Vec<File>,
    pub folders: Vec<Folder>,
    /// A file in the folder or below it is new or changed.
    pub has_changes: bool,
}

impl File {
    /// `path` is relative to the folder of the movie or show, with `/`.
    pub fn role(&self, path: &str, library: LibraryKind) -> FileRole {
        match self.disc {
            Disc::No => classify(path, library),
            Disc::Main => classify(&format!("{path}.iso"), library),
            Disc::Part => FileRole::Other,
        }
    }

    pub fn scanned(&self, role: FileRole, part: Option<u8>, version: Option<String>) -> ScannedFile {
        ScannedFile {
            path: self.path.clone(),
            size: self.size,
            modified: self.modified,
            role,
            part,
            version,
            change: self.change,
        }
    }
}

impl Folder {
    pub fn is_root(&self) -> bool {
        self.path.as_os_str().is_empty()
    }

    /// All files of the folder and below with their paths relative to it, except in folders to `skip`.
    pub fn all_files(&self, skip: &dyn Fn(&Folder) -> bool) -> Vec<(String, &File)> {
        let mut files = Vec::new();
        self.collect("", skip, &mut files);
        files
    }

    fn collect<'a>(&'a self, prefix: &str, skip: &dyn Fn(&Folder) -> bool, files: &mut Vec<(String, &'a File)>) {
        files.extend(self.files.iter().map(|file| (format!("{prefix}{}", file.name), file)));
        for folder in self.folders.iter().filter(|folder| !skip(folder)) {
            folder.collect(&format!("{prefix}{}/", folder.name), skip, files);
        }
    }
}
