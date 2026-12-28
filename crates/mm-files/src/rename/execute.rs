use std::collections::HashMap;
use std::hash::BuildHasher;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use mm_domain::ids::RootId;
use mm_domain::rename::{JournaledOperation, RenameOperation};

use super::paths::UnsafePaths;
use super::undo::{Step, TakeBack};
use super::{ItemOutcome, ItemState, PathFailure, RenameObserver, check, items, step};
use crate::error::FileError;
use crate::root::LibraryRoot;

/// Runs the operations the journal holds for a run, in their order. The whole plan is compared with the disk first; items
/// that no longer fit are left out. An item that fails is taken back, and the next one follows.
///
/// `cancel` stops before the next item. The observer hears of every item that was looked at.
pub fn execute_rename(
    operations: &[JournaledOperation],
    roots: &HashMap<RootId, PathBuf, impl BuildHasher>,
    observer: &mut dyn RenameObserver,
    cancel: &AtomicBool,
) {
    let roots = open_roots(roots);
    let refusals = check::check(operations, &roots);
    let mut unsafe_paths = UnsafePaths::default();
    for (item, refusal) in items(operations).zip(refusals) {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let dependency = unsafe_paths.first_of(item).map(|path| PathFailure::new(path, FileError::DependsOnFailed));
        let root_id = item[0].root_id;
        let (state, failures) = match (refusal.or(dependency), roots.get(&root_id)) {
            (Some(failure), _) => (ItemState::Unchanged, vec![failure]),
            (None, Some(Ok(root))) => match observer.start(&item[0]) {
                Ok(()) => run_item(item, root, observer),
                Err(error) => {
                    (ItemState::Unchanged, vec![PathFailure::new(step::main_path(&item[0].operation), error)])
                }
            },
            (None, _) => (ItemState::Unchanged, vec![PathFailure::new(Path::new(""), FileError::NotFound)]),
        };
        if state != ItemState::Done {
            unsafe_paths.add(item);
        }
        observer.item(&ItemOutcome { item: item[0].item, root_id, state, failures });
    }
}

pub(super) fn open_roots(
    roots: &HashMap<RootId, PathBuf, impl BuildHasher>,
) -> HashMap<RootId, Result<LibraryRoot, FileError>> {
    roots.iter().map(|(id, path)| (*id, LibraryRoot::open(path))).collect()
}

fn run_item(
    item: &[JournaledOperation],
    root: &LibraryRoot,
    observer: &mut dyn RenameObserver,
) -> (ItemState, Vec<PathFailure>) {
    let mut done = Vec::new();
    let mut not_trashed = Vec::new();
    let result = item.iter().try_for_each(|operation| {
        if let RenameOperation::Trash { path, .. } = &operation.operation {
            // The names are right without it, so this does not take them back. Nothing brings the file back either.
            not_trashed.extend(observer.trash(root, operation).err().map(|error| PathFailure::new(path, error)));
            return Ok(());
        }
        run_operation(operation, root, observer, &mut done)
    });
    let Err(failure) = result else {
        return (ItemState::Done, not_trashed);
    };
    tracing::warn!(error = %failure.error, "rename of an item failed, taking it back");
    let mut failures = vec![failure];
    TakeBack { root, observer, unsafe_paths: &mut UnsafePaths::default(), run: &[] }.item(&done, &mut failures);
    let state = if failures.len() == 1 { ItemState::Unchanged } else { ItemState::Partial };
    (state, failures)
}

fn run_operation<'a>(
    operation: &'a JournaledOperation,
    root: &LibraryRoot,
    observer: &mut dyn RenameObserver,
    done: &mut Vec<Step<'a>>,
) -> Result<(), PathFailure> {
    let path = step::main_path(&operation.operation);
    observer.before(operation.id).map_err(|error| PathFailure::new(path, FileError::Journal(error)))?;
    let result = step::run(root, &operation.operation);
    let is_done = matches!(result, Ok(true));
    if is_done {
        done.push(Step { operation, is_certain: true });
    }
    let noted = observer.after(operation.id, is_done);
    result?;
    noted.map_err(|error| PathFailure::new(path, FileError::Journal(error)))
}
