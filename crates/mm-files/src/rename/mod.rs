//! Runs a rename from its journal and takes it back.
//!
//! An item is renamed completely or not at all. The journal is written before and after every step, but a power cut can
//! lose its newest marks, so the undo compares with the disk.

mod check;
mod detours;
mod execute;
mod overlay;
mod paths;
pub(crate) mod step;
mod undo;

use std::path::{Path, PathBuf};

use mm_domain::ids::{ItemRef, RenameOperationId, RootId};
use mm_domain::rename::JournaledOperation;

use crate::error::FileError;
use crate::root::LibraryRoot;

pub use detours::settle_detours;
pub use execute::execute_rename;
pub(crate) use paths::path_key;
pub use step::is_same_entry;
pub use undo::undo_rename;

pub type JournalError = Box<dyn std::error::Error + Send + Sync>;

/// Keeps the journal and follows the progress.
pub trait RenameObserver {
    /// An item is next; `first` is the first of its operations. It stays as it is when this fails.
    ///
    /// # Errors
    /// Whatever speaks against the item now.
    fn start(&mut self, _first: &JournaledOperation) -> Result<(), FileError> {
        Ok(())
    }

    /// The operation is about to run. It does not run when this fails.
    ///
    /// # Errors
    /// The journal cannot be written.
    fn before(&mut self, operation: RenameOperationId) -> Result<(), JournalError>;

    /// `is_done` is the state to remember: `false` when there was nothing to do, when it failed, or when it was taken
    /// back.
    ///
    /// # Errors
    /// The journal cannot be written. A rename takes the item back then.
    fn after(&mut self, operation: RenameOperationId, is_done: bool) -> Result<(), JournalError>;

    /// Something moved on the disk while an item is taken back. Not every operation that is back needs that.
    fn moved_back(&mut self, _from: &Path, _to: &Path) {}

    /// Moves an unwanted file to the Trash, if it still is the one of the plan, and keeps the journal: the mark comes
    /// first, because the journal must never say less than what happened.
    ///
    /// # Errors
    /// The file stays where it is. The rename goes on without it.
    fn trash(&mut self, _root: &LibraryRoot, _operation: &JournaledOperation) -> Result<(), FileError> {
        Err(FileError::Trash("nobody takes it".to_owned()))
    }

    /// Whether the file or folder at a path, relative to the root of the item in work, is the one the library has there.
    /// An undo asks when the journal does not tell which of two files this is.
    fn is_known(&self, _path: &Path) -> bool {
        false
    }

    /// An undo found the file of an operation at none of its names. It goes on without it.
    ///
    /// # Errors
    /// The journal cannot be written.
    fn missing(&mut self, _operation: RenameOperationId) -> Result<(), JournalError> {
        Ok(())
    }

    /// An item is finished: the time to store its new paths.
    fn item(&mut self, outcome: &ItemOutcome);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemState {
    /// Renamed, or taken back by an undo.
    Done,
    /// Nothing on the disk is different from before.
    Unchanged,
    /// Some files have the new and some the old names: scan the item again.
    Partial,
}

#[derive(Debug)]
pub struct ItemOutcome {
    /// The other items of the same `ItemRename` share this outcome.
    pub item: ItemRef,
    pub root_id: RootId,
    pub state: ItemState,
    /// When done, only the unwanted files that stayed. Else the cause comes first, then what could not be taken back.
    pub failures: Vec<PathFailure>,
}

#[derive(Debug)]
pub struct PathFailure {
    /// Relative to the root.
    pub path: PathBuf,
    pub error: FileError,
}

impl PathFailure {
    fn new(path: &Path, error: impl Into<FileError>) -> Self {
        Self { path: path.to_owned(), error: error.into() }
    }
}

/// The operations of each item.
fn items(operations: &[JournaledOperation]) -> impl DoubleEndedIterator<Item = &[JournaledOperation]> {
    operations.chunk_by(|left, right| (left.item, left.root_id) == (right.item, right.root_id))
}
