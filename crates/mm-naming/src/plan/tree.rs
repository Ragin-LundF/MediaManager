use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::RootId;
use mm_domain::library::LibraryKind;
use mm_parser::classify;

use crate::discs::piece_of;
use crate::paths::path_key;

/// The files of each root while the plan is made, as folded paths. A folder exists as long as a file is in it.
#[derive(Debug, Default)]
pub struct Tree(HashMap<RootId, BTreeSet<String>>);

impl Tree {
    pub fn insert(&mut self, root: RootId, path: &Path) {
        self.0.entry(root).or_default().insert(path_key(path));
    }

    pub fn insert_files(&mut self, files: &[MediaFile]) {
        for file in files.iter().filter(|file| !file.missing) {
            self.insert(file.root_id, &file.path);
        }
    }

    /// The path itself, if it is a file, and all files below it.
    pub fn files_at<'a>(&'a self, root: RootId, key: &'a str) -> impl Iterator<Item = &'a str> {
        let files = self.0.get(&root);
        let exact = files.and_then(|files| files.get(key)).into_iter();
        let below = files.into_iter().flat_map(move |files| {
            let start = format!("{key}/");
            files.range(start.clone()..).take_while(move |file| file.starts_with(&start))
        });
        exact.chain(below).map(String::as_str)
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
        let files = self.0.get(&root)?;
        to.match_indices('/').map(|(end, _)| &to[..end]).find(|folder| files.contains(*folder)).map(str::to_owned)
    }

    pub fn rename(&mut self, root: RootId, from: &str, to: &str) {
        let moved: Vec<String> = self.files_at(root, from).map(str::to_owned).collect();
        let files = self.0.entry(root).or_default();
        for file in &moved {
            files.remove(file);
        }
        files.extend(moved.iter().map(|file| format!("{to}{}", &file[from.len()..])));
    }
}

/// Whether a path of the tree is a video; a disc folder counts as one file.
pub fn is_video(path: &str, library: LibraryKind) -> bool {
    piece_of(Path::new(path)).is_some() || classify(path, library) == FileRole::Video
}

pub fn is_at_or_below(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}
