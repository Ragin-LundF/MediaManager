//! Compares paths the way the most forgiving volumes do.

use std::collections::HashSet;
use std::path::Path;

use mm_domain::ids::RootId;
use mm_domain::rename::{JournaledOperation, RenameOperation};
use unicode_normalization::UnicodeNormalization;

/// The same for paths that differ in case or Unicode form only; `/` separates the parts. On a volume that tells such
/// names apart, this makes the checks stricter than needed.
pub fn path_key(path: &Path) -> String {
    let parts: Vec<_> = path.components().map(|part| part.as_os_str().to_string_lossy()).collect();
    parts.join("/").nfc().flat_map(char::to_lowercase).nfc().collect()
}

/// The keys of the folders above, from the top, and of the path itself.
pub fn prefixes(key: &str) -> impl Iterator<Item = &str> {
    key.match_indices('/').map(|(end, _)| &key[..end]).chain([key])
}

/// Paths that are not what later steps expect, because a move did not happen.
#[derive(Debug, Default)]
pub struct UnsafePaths(HashSet<(RootId, String)>);

impl UnsafePaths {
    pub fn add(&mut self, operations: &[JournaledOperation]) {
        for operation in operations {
            if let RenameOperation::Move { from, to } = &operation.operation {
                self.0.extend([from, to].map(|path| (operation.root_id, path_key(path))));
            }
        }
    }

    pub fn contains(&self, root: RootId, path: &Path) -> bool {
        !self.0.is_empty() && prefixes(&path_key(path)).any(|prefix| self.0.contains(&(root, prefix.to_owned())))
    }

    /// The first file an item would take from an unsafe place.
    pub fn first_of<'a>(&self, item: &'a [JournaledOperation]) -> Option<&'a Path> {
        item.iter().find_map(|operation| match &operation.operation {
            RenameOperation::Move { from, .. } if self.contains(operation.root_id, from) => Some(from.as_path()),
            _ => None,
        })
    }
}
