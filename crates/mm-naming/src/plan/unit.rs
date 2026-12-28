use std::path::{Path, PathBuf};

use mm_domain::ids::{ItemRef, RootId};
use mm_domain::rename::{ConflictReason, RenameConflict};

use crate::paths::{is_inside_root, is_same_spelling, slashed};

/// Names longer than this do not exist on common file systems.
const MAX_NAME_BYTES: usize = 255;
/// macOS allows 1,024 bytes for the whole path; this leaves room for the path of the root.
const MAX_PATH_BYTES: usize = 900;

#[derive(Debug, Clone)]
pub struct Step {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// The moves of one item, which are done together or not at all.
#[derive(Debug)]
pub struct Unit {
    pub items: Vec<ItemRef>,
    pub root: RootId,
    /// Index of the unit that must be done first.
    pub parent: Option<usize>,
    /// Moves of one phase may run in any order. Paths are those after the phases before.
    pub phases: [Vec<Step>; 3],
    /// A folder the item needs for itself.
    pub claim: Option<PathBuf>,
    pub conflicts: Vec<RenameConflict>,
    /// See [`mm_domain::rename::ItemRename::stays`].
    pub stays: Vec<PathBuf>,
}

impl Unit {
    pub fn new(item: ItemRef, root: RootId) -> Self {
        Self {
            items: vec![item],
            root,
            parent: None,
            phases: Default::default(),
            claim: None,
            conflicts: Vec::new(),
            stays: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.phases.iter().all(Vec::is_empty) && self.conflicts.is_empty()
    }

    pub fn conflict(&mut self, path: &Path, reason: ConflictReason) {
        self.conflicts.push(RenameConflict { path: path.to_owned(), reason });
    }

    /// Adds a move, unless the name is right already.
    pub fn add(&mut self, phase: usize, from: PathBuf, to: PathBuf) {
        if is_same_spelling(&from, &to) {
            return;
        }
        if !is_inside_root(&from) || !is_inside_root(&to) {
            self.conflict(&to, ConflictReason::OutsideRoot);
        } else if to.iter().any(|name| name.len() > MAX_NAME_BYTES) || slashed(&to).len() > MAX_PATH_BYTES {
            self.conflict(&to, ConflictReason::PathTooLong);
        }
        self.phases[phase].push(Step { from, to });
    }

    pub fn steps(&self) -> impl Iterator<Item = &Step> {
        self.phases.iter().flatten()
    }
}
