use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;
use std::path::{Path, PathBuf};

use mm_domain::ids::{RenameOperationId, RootId};
use mm_domain::rename::{JournaledOperation, RenameOperation};

use super::execute::open_roots;
use super::paths::path_key;
use super::undo::{is_at_or_below, is_still_taken};
use super::{JournalError, items, step};
use crate::error::FileError;
use crate::root::{LibraryRoot, parent};

type Note<'a> = dyn FnMut(RenameOperationId, bool) -> Result<(), JournalError> + 'a;

/// Leaves an interrupted run where it is, but with a journal that is up to date and without files under a hidden name:
/// they get their new one, or the old one when the new one is still taken or its folder was never made. `note` stores the
/// marks, in the order of the operations. Gives the detours whose file is at none of its names; the rest goes on.
///
/// # Errors
/// A file can be hidden in a library folder that is offline or cannot be read, both names are taken, or the journal cannot be written.
pub fn settle_detours(
    operations: &[JournaledOperation],
    roots: &HashMap<RootId, PathBuf, impl BuildHasher>,
    note: &mut Note,
) -> Result<Vec<RenameOperationId>, FileError> {
    let roots = open_roots(roots);
    let start = first_uncertain(operations);
    let uncertain: HashSet<_> = operations[start..].iter().map(|operation| operation.id).collect();
    let mut done: HashSet<_> =
        operations[..start].iter().filter(|operation| operation.done).map(|operation| operation.id).collect();
    done.extend(what_ran(&operations[start..], &roots)?);
    for operation in &operations[start..] {
        let has_run = match &operation.operation {
            // Nothing tells whether it is new, but the run needed it, and an undo removes only an empty one.
            RenameOperation::CreateFolder { path } => operations.iter().any(|later| {
                done.contains(&later.id) && later.root_id == operation.root_id && leads_into(&later.operation, path)
            }),
            _ => done.contains(&operation.id),
        };
        if has_run {
            note(operation.id, true).map_err(FileError::Journal)?;
            done.insert(operation.id);
        }
    }
    let mut missing = Vec::new();
    for item in items(operations) {
        for (index, operation) in item.iter().enumerate() {
            let RenameOperation::Move { from, to: hidden } = &operation.operation else { continue };
            if !operation.operation.is_detour() {
                continue;
            }
            let onwards = item[index + 1..].iter().find_map(|next| match &next.operation {
                RenameOperation::Move { from, to } if path_key(from) == path_key(hidden) => Some((next, to)),
                _ => None,
            });
            let Some(Ok(root)) = roots.get(&operation.root_id) else {
                let may_have_run = done.contains(&operation.id) || uncertain.contains(&operation.id);
                if may_have_run && onwards.is_none_or(|(next, _)| !done.contains(&next.id)) {
                    return Err(FileError::NotFound);
                }
                continue;
            };
            let is_free = |path: &Path| Ok::<_, FileError>(step::look_up(root, path)?.is_none());
            if is_free(hidden)? {
                let has_arrived = onwards.is_some_and(|(next, _)| done.contains(&next.id));
                let is_waiting = || {
                    let earlier = operations.iter().take_while(|earlier| earlier.id != operation.id);
                    let mut earlier = earlier.filter(|earlier| earlier.root_id == operation.root_id);
                    earlier.any(|earlier| !done.contains(&earlier.id) && leads_to(&earlier.operation, from))
                };
                let may_have_run = done.contains(&operation.id) || uncertain.contains(&operation.id) && !is_waiting();
                // Another file can still have the new name.
                let is_target_free = match onwards {
                    Some((next, to)) => is_free(to)? || is_still_taken(root, operations, next, to)?,
                    None => true,
                };
                if may_have_run && !has_arrived && is_free(from)? && is_target_free {
                    missing.push(operation.id);
                }
                continue;
            }
            let onwards = match onwards {
                // Its folder is only made when the old name is gone too.
                Some((_, to)) if !is_free(to)? || (root.folder(parent(to)).is_err() && is_free(from)?) => None,
                onwards => onwards,
            };
            let to = onwards.map_or(from, |(_, to)| to);
            root.create_folders(parent(to))?;
            step::move_entry(root, hidden, to)?;
            if let Some((next, _)) = onwards {
                for folder in item.iter().filter(|folder| uncertain.contains(&folder.id) && !done.contains(&folder.id))
                {
                    let RenameOperation::CreateFolder { path } = &folder.operation else { continue };
                    if is_at_or_below(&path_key(to), path) {
                        note(folder.id, true).map_err(FileError::Journal)?;
                    }
                }
                if done.insert(operation.id) {
                    note(operation.id, true).map_err(FileError::Journal)?;
                }
                note(next.id, true).map_err(FileError::Journal)?;
            } else {
                note(operation.id, false).map_err(FileError::Journal)?;
            }
        }
    }
    Ok(missing)
}

fn leads_into(operation: &RenameOperation, folder: &Path) -> bool {
    matches!(operation, RenameOperation::Move { to, .. } if is_at_or_below(&path_key(to), folder))
}

/// Whether a move brings the file or folder that is expected at `path`.
fn leads_to(operation: &RenameOperation, path: &Path) -> bool {
    matches!(operation, RenameOperation::Move { to, .. } if is_at_or_below(&path_key(path), to))
}

/// Marks get lost from the end only: without one before the last known one, an operation did not run.
pub fn first_uncertain(operations: &[JournaledOperation]) -> usize {
    operations.iter().rposition(|operation| operation.done).map_or(0, |last| last + 1)
}

/// The moves among operations without marks that did run. One name can be the new one of a file and the old one of the
/// next, so a single move proves nothing: the point where the run stopped is the one that the most names speak for.
fn what_ran(
    operations: &[JournaledOperation],
    roots: &HashMap<RootId, Result<LibraryRoot, FileError>>,
) -> Result<Vec<RenameOperationId>, FileError> {
    let mut moves = Vec::new();
    // Names that speak against it, less those that speak for it.
    let mut doubt = 0;
    let mut best = (0, 0);
    for item in items(operations) {
        let Some(Ok(root)) = roots.get(&item[0].root_id) else { break };
        let before = doubt;
        for operation in item {
            let RenameOperation::Move { from, to } = &operation.operation else { continue };
            // A new folder with the old name says nothing.
            let is_made_again = item.iter().any(|other| {
                matches!(&other.operation, RenameOperation::CreateFolder { path } if path_key(path) == path_key(from))
            });
            if !is_made_again {
                doubt += if step::look_up(root, from)?.is_some() { 1 } else { -1 };
            }
            doubt += if step::look_up(root, to)?.is_some() { -1 } else { 1 };
            moves.push(operation.id);
            if doubt < best.0 {
                best = (doubt, moves.len());
            }
        }
        // It did not run, and so did none after it.
        if doubt > before {
            break;
        }
    }
    moves.truncate(best.1);
    Ok(moves)
}
