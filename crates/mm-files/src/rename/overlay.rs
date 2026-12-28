//! The disk as it will look in the middle of a plan.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::paths::{path_key, prefixes};

/// Where the thing at a path comes from.
#[derive(Debug, PartialEq, Eq)]
pub enum Origin {
    /// Whatever is at this path of the untouched disk, if anything.
    Disk(PathBuf),
    NewFolder,
    Nothing,
}

#[derive(Debug)]
enum Change {
    Gone,
    Arrived { from: PathBuf },
    Created,
}

#[derive(Debug, Default)]
pub struct Overlay {
    /// The changes at each path with their time, oldest first.
    changes: HashMap<String, Vec<(usize, Change)>>,
    /// Paths of the changes in order.
    log: Vec<(usize, String)>,
    now: usize,
}

impl Overlay {
    pub fn now(&self) -> usize {
        self.now
    }

    pub fn create(&mut self, path: &Path) {
        self.now += 1;
        self.push(path, Change::Created);
    }

    pub fn remove(&mut self, path: &Path) {
        self.now += 1;
        self.push(path, Change::Gone);
    }

    pub fn rename(&mut self, from: &Path, to: &Path) {
        self.now += 1;
        self.push(from, Change::Gone);
        // Last, so that it counts when only the case differs.
        self.push(to, Change::Arrived { from: from.to_owned() });
    }

    /// Forgets everything after `time`.
    pub fn revert_to(&mut self, time: usize) {
        while let Some((_, key)) = self.log.pop_if(|(at, _)| *at > time) {
            if let Some(changes) = self.changes.get_mut(&key) {
                changes.pop();
            }
        }
        self.now = time;
    }

    pub fn origin(&self, path: &Path) -> Origin {
        let mut path = path.to_owned();
        let mut end = usize::MAX;
        loop {
            let key = path_key(&path);
            let latest = prefixes(&key)
                .enumerate()
                .filter_map(|(index, prefix)| {
                    let (at, change) = self.changes.get(prefix)?.iter().rev().find(|(at, _)| *at < end)?;
                    Some((*at, index + 1, change))
                })
                .max_by_key(|(at, _, change)| (*at, !matches!(change, Change::Gone)));
            match latest {
                None => return Origin::Disk(path),
                Some((_, depth, Change::Created)) if depth == path.components().count() => return Origin::NewFolder,
                Some((_, _, Change::Gone | Change::Created)) => return Origin::Nothing,
                Some((at, depth, Change::Arrived { from })) => {
                    path = from.components().chain(path.components().skip(depth)).collect();
                    end = at;
                }
            }
        }
    }

    fn push(&mut self, path: &Path, change: Change) {
        let key = path_key(path);
        self.changes.entry(key.clone()).or_default().push((self.now, change));
        self.log.push((self.now, key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(overlay: &Overlay, path: &str) -> Origin {
        overlay.origin(Path::new(path))
    }

    fn disk(path: &str) -> Origin {
        Origin::Disk(path.into())
    }

    #[test]
    fn follows_files_through_moved_folders() {
        let mut overlay = Overlay::default();
        overlay.rename(Path::new("Old"), Path::new("New"));
        overlay.rename(Path::new("New/a"), Path::new("New/b"));
        overlay.create(Path::new("Old"));

        assert_eq!(origin(&overlay, "New/b/c"), disk("Old/a/c"));
        assert_eq!(origin(&overlay, "New/a"), Origin::Nothing);
        assert_eq!(origin(&overlay, "New/x"), disk("Old/x"));
        assert_eq!(origin(&overlay, "Old"), Origin::NewFolder);
        assert_eq!(origin(&overlay, "Old/a"), Origin::Nothing);
    }

    #[test]
    fn follows_a_swap_and_a_change_of_case() {
        let mut overlay = Overlay::default();
        overlay.rename(Path::new("a"), Path::new("tmp"));
        overlay.rename(Path::new("b"), Path::new("a"));
        overlay.rename(Path::new("tmp"), Path::new("b"));
        let before = overlay.now();
        overlay.rename(Path::new("a"), Path::new("A"));

        assert_eq!(origin(&overlay, "A"), disk("b"));
        assert_eq!(origin(&overlay, "b"), disk("a"));
        assert_eq!(origin(&overlay, "tmp"), Origin::Nothing);
        overlay.revert_to(before);
        assert_eq!(origin(&overlay, "a"), disk("b"));
    }
}
