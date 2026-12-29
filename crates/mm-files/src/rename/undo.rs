use std::collections::HashMap;
use std::hash::BuildHasher;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use mm_domain::ids::RootId;
use mm_domain::rename::{DETOUR_PREFIX, JournaledOperation, RenameOperation};

use super::detours::first_uncertain;
use super::execute::open_roots;
use super::paths::{UnsafePaths, path_key, prefixes};
use super::{ItemOutcome, ItemState, PathFailure, RenameObserver, items, step};
use crate::error::FileError;
use crate::root::{LibraryRoot, parent};

/// Takes a run back, the last operation first, and restores as much as it can. Running it again after an interruption
/// goes on where it stopped.
///
/// `was_interrupted`: the run never got the state `Finished`, so the marks of its last operations can be missing. The
/// observer hears of every item that had something to take back.
pub fn undo_rename(
    operations: &[JournaledOperation],
    roots: &HashMap<RootId, PathBuf, impl BuildHasher>,
    was_interrupted: bool,
    observer: &mut dyn RenameObserver,
    cancel: &AtomicBool,
) {
    let roots = open_roots(roots);
    let first_uncertain = if was_interrupted { first_uncertain(operations) } else { operations.len() };
    let mut unsafe_paths = UnsafePaths::default();
    let mut end = operations.len();
    for item in items(operations).rev() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let start = end - item.len();
        end = start;
        let steps: Vec<Step> = item
            .iter()
            .enumerate()
            .filter(|(index, operation)| operation.done || start + index >= first_uncertain)
            .map(|(_, operation)| Step { operation, is_certain: operation.done })
            .collect();
        if steps.is_empty() {
            continue;
        }
        let root_id = item[0].root_id;
        let mut failures = Vec::new();
        let count = if let Err(error) = observer.start(&item[0]) {
            failures.push(PathFailure::new(step::main_path(&item[0].operation), error));
            0
        } else if let Some(Ok(root)) = roots.get(&root_id) {
            TakeBack { root, observer, unsafe_paths: &mut unsafe_paths, run: operations }.item(&steps, &mut failures)
        } else {
            failures.push(PathFailure::new(Path::new(""), FileError::NotFound));
            0
        };
        let state = match (failures.is_empty(), count) {
            (true, 0) => continue,
            (true, _) => ItemState::Done,
            (false, 0) => ItemState::Unchanged,
            (false, _) => ItemState::Partial,
        };
        observer.item(&ItemOutcome { item: item[0].item, root_id, state, failures });
    }
}

pub struct Step<'a> {
    pub operation: &'a JournaledOperation,
    /// Without a mark in the journal the disk decides whether it ran.
    pub is_certain: bool,
}

pub struct TakeBack<'a> {
    pub root: &'a LibraryRoot,
    pub observer: &'a mut dyn RenameObserver,
    pub unsafe_paths: &'a mut UnsafePaths,
    /// All operations of the run, to understand an undo that was interrupted.
    pub run: &'a [JournaledOperation],
}

impl TakeBack<'_> {
    /// Returns how many operations are back.
    pub fn item(&mut self, steps: &[Step], failures: &mut Vec<PathFailure>) -> usize {
        let mut count = 0;
        for step in steps.iter().rev() {
            match self.step(step) {
                Ok(false) => {}
                Ok(true) => {
                    count += 1;
                    if let Err(error) = self.observer.after(step.operation.id, false) {
                        // Harmless: the next undo sees on the disk that it is back.
                        tracing::warn!(%error, "an undone operation could not be noted");
                    }
                }
                Err(PathFailure { error: FileError::Missing, path }) => {
                    if let Err(error) = self.observer.missing(step.operation.id) {
                        failures.push(PathFailure::new(&path, FileError::Journal(error)));
                    }
                }
                Err(failure) => {
                    self.unsafe_paths.add(std::slice::from_ref(step.operation));
                    failures.push(failure);
                }
            }
        }
        count
    }

    /// Returns whether the operation is back now; `false` when it never ran or left something behind on purpose.
    fn step(&mut self, step: &Step) -> Result<bool, PathFailure> {
        match &step.operation.operation {
            RenameOperation::CreateFolder { path }
                if !step.is_certain && self.is_made_by_run(step.operation, path)? =>
            {
                step::remove_empty(self.root, path).map_err(|error| PathFailure::new(path, error))
            }
            // Without a mark the folder may have been there before.
            RenameOperation::CreateFolder { .. } | RenameOperation::RemoveEmptyFolder { .. } if !step.is_certain => {
                Ok(false)
            }
            RenameOperation::CreateFolder { path } => {
                step::remove_empty(self.root, path).map_err(|error| PathFailure::new(path, error))
            }
            RenameOperation::RemoveEmptyFolder { path } => match step::create_folder(self.root, path) {
                Ok(_) => Ok(true),
                // The folder above is back at its old name already; moves make the folders they need.
                Err(FileError::NotFound) => Ok(false),
                Err(error) => Err(PathFailure::new(path, error)),
            },
            // Only the user can put it back, and then there is nothing left to say about it.
            RenameOperation::Trash { path, size, .. } => {
                let there = step::look_up(self.root, path).map_err(|error| PathFailure::new(path, error))?;
                Ok(step.is_certain && there.is_some_and(|file| file.len() == *size))
            }
            RenameOperation::Move { from, to } => {
                self.move_back(step, from, to).map_err(|error| PathFailure::new(to, error))
            }
        }
    }

    fn move_back(&mut self, step: &Step, from: &Path, to: &Path) -> Result<bool, FileError> {
        if self.unsafe_paths.contains(step.operation.root_id, to) {
            return if step.is_certain { Err(FileError::DependsOnFailed) } else { Ok(false) };
        }
        let new = step::look_up(self.root, to)?;
        let old = step::look_up(self.root, from)?;
        if !step.is_certain
            && new.is_some()
            && old.is_none()
            && is_still_taken(self.root, self.run, step.operation, to)?
        {
            return Ok(false);
        }
        if !step.is_certain && new.is_some() && old.is_none() && self.is_unclear(step.operation, from, to) {
            return if self.observer.is_known(to) { Ok(false) } else { Err(FileError::Unclear) };
        }
        match (new, old) {
            (Some(new), old) if old.is_none() || step::is_same_entry(from, to, &new, old.as_ref()) => {
                self.root.create_folders(parent(from))?;
                step::move_entry(self.root, to, from)?;
                self.observer.moved_back(to, from);
                Ok(true)
            }
            (None, Some(_)) => Ok(step.is_certain),
            // A file under a hidden name must not be forgotten, also when no mark tells that it got there.
            (None, None) if step.is_certain || step.operation.operation.is_detour() => {
                if self.is_trashed_later(step.operation, to) {
                    Ok(false)
                } else if self.is_further_back(step.operation, from)? {
                    Ok(step.is_certain)
                } else if self.run.is_empty() {
                    // An item that failed is taken back at once: nobody else had the time to take the file.
                    Err(FileError::NotFound)
                } else if is_hidden(from) {
                    // The step before knows the old name.
                    Ok(false)
                } else {
                    Err(FileError::Missing)
                }
            }
            (Some(_), Some(_)) if step.is_certain => {
                if self.is_name_given_back(step.operation, to)? {
                    Ok(true)
                } else {
                    Err(FileError::TargetExists)
                }
            }
            _ => Ok(false),
        }
    }

    /// Whether an earlier move of the run took away what was at `path`: the folder that is there now is a new one.
    fn is_made_by_run(&self, operation: &JournaledOperation, path: &Path) -> Result<bool, PathFailure> {
        let key = path_key(path);
        let mut moves = self.moves_before(operation).filter(|(_, from, _)| path_key(from) == key);
        moves.try_fold(false, |is_made, (_, _, to)| {
            let there = step::look_up(self.root, to).map_err(|error| PathFailure::new(to, error))?;
            Ok(is_made || there.is_some())
        })
    }

    /// The moves of the same root before an operation.
    fn moves_before(
        &self,
        operation: &JournaledOperation,
    ) -> impl Iterator<Item = (&JournaledOperation, &Path, &Path)> {
        let (id, root_id) = (operation.id, operation.root_id);
        let earlier = self.run.iter().take_while(move |earlier| earlier.id != id);
        earlier.filter(move |earlier| earlier.root_id == root_id).filter_map(|earlier| match &earlier.operation {
            RenameOperation::Move { from, to } => Some((earlier, from.as_path(), to.as_path())),
            _ => None,
        })
    }

    /// Names that go round in a circle look the same before the first and after the last move. Only the journal knows
    /// which of the two it is, and here it has no marks.
    fn is_unclear(&self, operation: &JournaledOperation, from: &Path, to: &Path) -> bool {
        let (from, to) = (path_key(from), path_key(to));
        let mut is_source_made = false;
        let mut is_target_vacated = false;
        for (_, earlier_from, earlier_to) in self.moves_before(operation).filter(|(earlier, ..)| !earlier.done) {
            is_source_made |= is_at_or_below(&from, earlier_to);
            // A folder can get into a new one with its own old name.
            is_target_vacated |= is_at_or_below(&to, earlier_from) && path_key(earlier_to) != from;
        }
        is_source_made && is_target_vacated
    }

    /// Whether the run moved the file at `to` to the Trash in the end: it is missed at none of its names.
    fn is_trashed_later(&self, operation: &JournaledOperation, to: &Path) -> bool {
        let later = self.run.iter().skip_while(|later| later.id != operation.id).skip(1);
        let mut now = to.to_owned();
        for later in later.filter(|later| later.done && later.root_id == operation.root_id) {
            match &later.operation {
                RenameOperation::Trash { path, .. } if path_key(path) == path_key(&now) => return true,
                RenameOperation::Move { from, to } if is_at_or_below(&path_key(&now), from) => {
                    let rest = now.components().skip(from.components().count());
                    now = to.components().chain(rest).collect();
                }
                _ => {}
            }
        }
        false
    }

    /// Whether an earlier undo, cut off before that was noted, already took back the moves that led to `from` too.
    fn is_further_back(&self, operation: &JournaledOperation, from: &Path) -> Result<bool, FileError> {
        let mut path = from.to_owned();
        let moves: Vec<_> = self.moves_before(operation).collect();
        for (_, earlier_from, earlier_to) in moves.into_iter().rev() {
            if is_at_or_below(&path_key(&path), earlier_to) {
                let rest = path.components().skip(earlier_to.components().count());
                path = earlier_from.components().chain(rest).collect();
                if step::look_up(self.root, &path)?.is_some() {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Whether the file at `to` is the one that had this name before the run: an earlier undo already returned it, and was
    /// cut off before that was noted.
    fn is_name_given_back(&self, operation: &JournaledOperation, to: &Path) -> Result<bool, FileError> {
        let key = path_key(to);
        for (_, _, earlier_to) in self.moves_before(operation).filter(|(_, from, _)| is_at_or_below(&key, from)) {
            if step::look_up(self.root, earlier_to)?.is_none() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn is_hidden(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(DETOUR_PREFIX))
}

/// Whether what is at `to` is no file of this move, but one that an earlier move without a mark had to take away first:
/// it is not at its next name. The file of the move itself does not count.
pub(super) fn is_still_taken(
    root: &LibraryRoot,
    run: &[JournaledOperation],
    operation: &JournaledOperation,
    to: &Path,
) -> Result<bool, FileError> {
    let key = path_key(to);
    let own = if let RenameOperation::Move { from, .. } = &operation.operation { Some(path_key(from)) } else { None };
    let is_own = |next: &Path| own.as_deref() == Some(&*path_key(next));
    let earlier = run.iter().take_while(|earlier| earlier.id != operation.id);
    for earlier in earlier.filter(|earlier| !earlier.done && earlier.root_id == operation.root_id) {
        if let RenameOperation::Move { from, to: next } = &earlier.operation
            && is_at_or_below(&key, from)
            && !is_own(next)
            && step::look_up(root, next)?.is_none()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn is_at_or_below(key: &str, folder: &Path) -> bool {
    let folder = path_key(folder);
    prefixes(key).any(|prefix| prefix == folder)
}
