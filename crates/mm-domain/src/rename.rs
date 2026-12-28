//! Rename plans: what a rename will do, before it touches the disk. The journal for undo stores them.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ids::{ItemRef, RenameOperationId, RenameRunId, RootId, Timestamp};

/// All paths are relative to the root of the item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum RenameOperation {
    CreateFolder { path: PathBuf },
    Move { from: PathBuf, to: PathBuf },
    RemoveEmptyFolder { path: PathBuf },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictReason {
    /// A file that is not part of the plan already has the name.
    TargetExists,
    /// Two files of the plan would get the same name.
    DuplicateTarget,
    /// The template left a folder or file name empty.
    EmptyName,
    /// The file to move is gone.
    SourceMissing,
    PathTooLong,
    OutsideRoot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameConflict {
    /// The target that cannot be used.
    pub path: PathBuf,
    pub reason: ConflictReason,
}

/// The rename of one movie, show or episode. An item with conflicts is skipped as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRename {
    pub item: ItemRef,
    pub root_id: RootId,
    /// In the order they must run.
    pub operations: Vec<RenameOperation>,
    pub conflicts: Vec<RenameConflict>,
}

/// Items that already have the right names are left out.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RenamePlan {
    pub items: Vec<ItemRename>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenameRunState {
    /// Running, or interrupted when no job is working on it.
    Open,
    Finished,
    Undone,
}

/// One entry of the rename history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameRun {
    pub id: RenameRunId,
    pub started: Timestamp,
    pub state: RenameRunState,
    pub item_count: u32,
}

/// An operation as the journal knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournaledOperation {
    pub id: RenameOperationId,
    pub item: ItemRef,
    pub root_id: RootId,
    pub operation: RenameOperation,
    /// A crash can lose the newest marks: look at the disk before trusting `false`.
    pub done: bool,
}
