//! What the library remembers of a root, compared with what is there.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Bound;
use std::path::Path;
use std::sync::OnceLock;

use mm_domain::files::KnownFile;
use mm_domain::ids::{MediaFileId, Timestamp};
use mm_domain::library::LibraryRoot;

use crate::names::{composed, folded};
use crate::part::Part;
use crate::result::FileChange;
use crate::walk::{Folder, Problem};

pub struct Snapshot<'a> {
    root: &'a Path,
    files: ByPath<'a, &'a KnownFile>,
    /// Files that are not missing, by their path without regard to case. Only made when a path is new.
    folded: OnceLock<HashMap<String, &'a KnownFile>>,
    /// The missing ones.
    missing: HashMap<String, &'a KnownFile>,
}

/// Sorted, so that everything below a folder lies side by side.
pub type ByPath<'a, T> = BTreeMap<Cow<'a, str>, T>;

/// Files that are gone, and the folders this touches.
pub struct Vanished {
    pub ids: Vec<MediaFileId>,
    /// All folders above them, except the root.
    folders: HashSet<String>,
    from_root: bool,
}

impl<'a> Snapshot<'a> {
    pub fn new(root: &'a LibraryRoot, known: &'a [KnownFile]) -> Self {
        let files = known.iter().filter(|file| file.root_id == root.id);
        let files: ByPath<_> = files.filter_map(|file| Some((key(&file.path)?, file))).collect();
        let missing = files.iter().filter(|(_, file)| file.missing).map(|(path, file)| (folded(path), *file)).collect();
        Self { root: &root.path, files, folded: OnceLock::new(), missing }
    }

    pub fn known(&self) -> impl Iterator<Item = &'a KnownFile> {
        self.files.values().copied()
    }

    pub fn has_files(&self) -> bool {
        self.files.values().any(|file| !file.missing)
    }

    pub fn change_of(&self, path: &Path, size: u64, modified: Timestamp) -> FileChange {
        let Some(key) = key(path) else { return FileChange::New };
        let Some(known) = self.files.get(&key) else {
            return self.in_other_case(path, &key).map_or(FileChange::New, |known| FileChange::Changed(known.id));
        };
        let is_same = !known.missing
            && known.size == size
            && known.modified == modified
            && known.path.as_os_str() == path
            && !self.has_missing_twin(known, &key);
        if is_same { FileChange::Unchanged(known.id) } else { FileChange::Changed(known.id) }
    }

    /// The file the library knows with another case in its path, when both paths lead to the same file.
    fn in_other_case(&self, path: &Path, key: &str) -> Option<&'a KnownFile> {
        let present = || {
            let files = self.files.iter().filter(|(_, file)| !file.missing);
            files.map(|(path, file)| (folded(path), *file)).collect()
        };
        let known = *self.folded.get_or_init(present).get(&folded(key))?;
        let real = |path: &Path| self.root.join(path).canonicalize().ok();
        (real(&known.path)? == real(path)?).then_some(known)
    }

    /// Whether the item of the file has it a second time, in another case and missing.
    fn has_missing_twin(&self, known: &KnownFile, key: &str) -> bool {
        if self.missing.is_empty() {
            return false;
        }
        let twin = self.missing.get(&folded(key));
        twin.is_some_and(|twin| twin.owners.iter().any(|owner| known.owners.contains(owner)))
    }

    /// Whether the library has files at or below `path` that are not among `seen`.
    pub fn has_others_in(&self, path: &Path, seen: &HashSet<MediaFileId>) -> bool {
        let Some(path) = key(path) else { return false };
        at_or_below(&self.files, &path).any(|file| !file.missing && !seen.contains(&file.id))
    }

    /// Files that were there and are not any more. What lies behind an unreadable path or outside of `part` is unknown, not
    /// gone.
    pub fn vanished(&self, tree: &Folder, problems: &[Problem], part: Option<&Part>) -> Vanished {
        let mut seen = HashSet::with_capacity(self.files.len());
        collect_ids(tree, &mut seen);
        let unreadable: Vec<_> = problems.iter().filter_map(|problem| key(&problem.path)).collect();
        let is_unreadable =
            |path: &str| unreadable.iter().any(|unreadable| Path::new(path).starts_with(unreadable.as_ref()));

        let mut vanished = Vanished { ids: Vec::new(), folders: HashSet::new(), from_root: false };
        for (path, file) in &self.files {
            if file.missing || seen.contains(&file.id) || is_unreadable(path) {
                continue;
            }
            if part.is_some_and(|part| !part.holds(&file.path)) {
                continue;
            }
            vanished.ids.push(file.id);
            let mut folders = Path::new(path.as_ref()).ancestors().skip(1).filter_map(Path::to_str).peekable();
            vanished.from_root |= folders.peek().is_some_and(|folder| folder.is_empty());
            vanished.folders.extend(folders.filter(|folder| !folder.is_empty()).map(str::to_owned));
        }
        vanished.ids.sort_unstable();
        vanished
    }
}

impl Vanished {
    /// Whether anything in the folder is not as before. For the root only the files directly in it count.
    pub fn is_touched(&self, folder: &Folder) -> bool {
        if folder.is_root() {
            return self.from_root || folder.files.iter().any(|file| !matches!(file.change, FileChange::Unchanged(_)));
        }
        folder.has_changes || key(&folder.path).is_some_and(|key| self.folders.contains(key.as_ref()))
    }
}

pub fn at_or_below<'m, T>(files: &'m ByPath<'_, T>, path: &str) -> impl Iterator<Item = &'m T> {
    let folder = format!("{path}/");
    let below = files.range::<str, _>((Bound::Included(folder.as_str()), Bound::Unbounded));
    files
        .get(path)
        .into_iter()
        .chain(below.take_while(move |(path, _)| path.starts_with(&folder)).map(|(_, file)| file))
}

pub fn key(path: &Path) -> Option<Cow<'_, str>> {
    path.to_str().map(composed)
}

pub fn collect_ids(folder: &Folder, seen: &mut HashSet<MediaFileId>) {
    seen.extend(folder.files.iter().filter_map(|file| file.change.known()));
    for child in &folder.folders {
        collect_ids(child, seen);
    }
}
