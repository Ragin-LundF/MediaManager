use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::RootId;
use mm_domain::library::LibraryKind;
use mm_parser::classify;

use crate::discs::piece_of;
use crate::paths::{is_same_spelling, path_key};

/// The files of each root while the plan is made, as folded paths with their real ones. A folder exists as long as a file
/// is in it.
#[derive(Debug, Clone, Default)]
pub struct Tree {
    files: HashMap<RootId, BTreeMap<String, PathBuf>>,
    /// Paths that no file spells like this, so that the files of a big folder are searched once and not for each move.
    unknown: HashSet<(RootId, PathBuf)>,
}

impl Tree {
    pub fn insert(&mut self, root: RootId, path: &Path) {
        self.files.entry(root).or_default().insert(path_key(path), path.to_owned());
    }

    pub fn insert_files(&mut self, files: &[MediaFile]) {
        for file in files.iter().filter(|file| !file.missing) {
            self.insert(file.root_id, &file.path);
        }
    }

    /// The path itself, if it is a file, and all files below it.
    pub fn files_at<'a>(&'a self, root: RootId, key: &'a str) -> impl Iterator<Item = &'a str> {
        self.entries_at(root, key).map(|(key, _)| key)
    }

    fn entries_at<'a>(&'a self, root: RootId, key: &'a str) -> impl Iterator<Item = (&'a str, &'a Path)> {
        let files = self.files.get(&root);
        let exact = files.and_then(|files| files.get_key_value(key)).into_iter();
        let below = files.into_iter().flat_map(move |files| {
            let start = format!("{key}/");
            files.range(start.clone()..).take_while(move |(file, _)| file.starts_with(&start))
        });
        exact.chain(below).map(|(key, path)| (key.as_str(), path.as_path()))
    }

    pub fn exists(&self, root: RootId, key: &str) -> bool {
        self.files_at(root, key).next().is_some()
    }

    /// What keeps `from` from moving to `to`: a file there, or `from` itself when one lies inside the other.
    pub fn obstacle(&self, root: RootId, from: &str, to: &str) -> Option<String> {
        if from == to {
            return None;
        }
        if let Some(file) = self.files_at(root, to).find(|file| !is_at_or_below(file, from)) {
            return Some(file.to_owned());
        }
        if is_at_or_below(to, from) || is_at_or_below(from, to) {
            return Some(from.to_owned());
        }
        // A file where a folder is needed.
        let files = self.files.get(&root)?;
        to.match_indices('/').map(|(end, _)| &to[..end]).find(|folder| files.contains_key(*folder)).map(str::to_owned)
    }

    /// The path as the existing files spell it, as far as there are any.
    pub fn spelled(&mut self, root: RootId, path: &Path) -> PathBuf {
        let mut spelled = PathBuf::new();
        for (depth, name) in path.iter().enumerate() {
            spelled.push(name);
            let key = path_key(&spelled);
            let mut names = self.entries_at(root, &key).filter_map(|(_, file)| file.iter().nth(depth)).peekable();
            let Some(first) = names.peek().map(|first| spelled.with_file_name(first)) else { continue };
            let is_name = |other: &std::ffi::OsStr| is_same_spelling(Path::new(other), Path::new(name));
            if self.unknown.contains(&(root, spelled.clone())) || !names.any(is_name) {
                drop(names);
                self.unknown.insert((root, std::mem::replace(&mut spelled, first)));
            }
        }
        spelled
    }

    /// Returns the moved files as they were.
    pub fn rename(&mut self, root: RootId, from: &Path, to: &Path) -> Vec<(String, PathBuf)> {
        // They can be spelled like this from now on.
        self.unknown.retain(|(_, path)| !to.starts_with(path));
        let from = path_key(from);
        let moved: Vec<_> = self.entries_at(root, &from).map(|(key, path)| (key.to_owned(), path.to_owned())).collect();
        self.remove(root, &from);
        let depth = Path::new(&from).iter().count();
        for (_, path) in &moved {
            self.insert(root, &to.iter().chain(path.iter().skip(depth)).collect::<PathBuf>());
        }
        moved
    }

    /// Takes a rename back.
    pub fn restore(&mut self, root: RootId, to: &Path, files: Vec<(String, PathBuf)>) {
        self.unknown.clear();
        self.remove(root, &path_key(to));
        self.files.entry(root).or_default().extend(files);
    }

    fn remove(&mut self, root: RootId, key: &str) {
        let files: Vec<String> = self.files_at(root, key).map(str::to_owned).collect();
        let known = self.files.entry(root).or_default();
        for file in files {
            known.remove(&file);
        }
    }
}

/// Whether a path of the tree is a video; a disc folder counts as one file.
pub fn is_video(path: &str, library: LibraryKind) -> bool {
    piece_of(Path::new(path)).is_some() || classify(path, library) == FileRole::Video
}

pub fn is_at_or_below(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}
