//! Finds the video a file belongs to by its name: `Heat-poster.jpg` belongs to `Heat.mkv`.

use std::collections::HashMap;

use crate::names::{folded, stem};

/// Names of videos without extension, each with the index of its group.
#[derive(Default)]
pub struct Bases(HashMap<String, usize>);

impl Bases {
    pub fn add(&mut self, base: &str, group: usize) {
        self.0.insert(folded(base), group);
    }

    /// The group whose name is the longest start of `path`. "Heat 2-poster.jpg" does not belong to "Heat".
    #[must_use]
    pub fn find(&self, path: &str) -> Option<usize> {
        let path = folded(path);
        self.0.get(&path).copied().or_else(|| {
            let mut ends = path.rmatch_indices(['.', '-', '_', '/']);
            ends.find_map(|(end, _)| self.0.get(&path[..end]).copied())
        })
    }

    /// `Heat.jpg` next to `Heat.mkv`
    #[must_use]
    pub fn is_exact(&self, path: &str) -> bool {
        self.0.contains_key(&folded(stem(path)))
    }
}
