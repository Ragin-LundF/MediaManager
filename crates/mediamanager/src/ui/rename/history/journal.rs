//! What a past rename did, from its journal.

use std::ffi::OsStr;
use std::iter;

use mm_domain::rename::{ItemRename, JournaledOperation, RenameOperation, RenameRunState};

use super::super::model::{PathChange, changes, sides};

/// An old and a new name, as the list shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub from: String,
    pub to: String,
    pub is_folder: bool,
}

/// What stands for the whole run: its first file.
pub fn first(state: RenameRunState, operations: &[JournaledOperation]) -> Option<Line> {
    let mut first_folder = None;
    for title in titles(state, operations) {
        if let Some(file) = title.iter().find(|line| !line.is_folder) {
            return Some(file.clone());
        }
        first_folder = first_folder.or_else(|| title.into_iter().next());
    }
    first_folder
}

pub fn lines(state: RenameRunState, operations: &[JournaledOperation]) -> Vec<Line> {
    titles(state, operations).into_iter().flatten().collect()
}

/// The names of one title after the other. The journal does not name titles, but each one has a folder.
fn titles(state: RenameRunState, operations: &[JournaledOperation]) -> Vec<Vec<Line>> {
    // Other states have no marks to rely on: undone ones lost them, and a crash can lose the newest.
    let has_marks = state == RenameRunState::Finished;
    let moves = operations.iter().filter(|operation| folder(operation).is_some() && (operation.done || !has_marks));
    let moves: Vec<&JournaledOperation> = moves.collect();
    let titles = moves.chunk_by(|a, b| a.root_id == b.root_id && folder(a) == folder(b)).map(|title| {
        let item = ItemRename {
            item: title[0].item,
            also: Vec::new(),
            root_id: title[0].root_id,
            operations: title.iter().map(|operation| operation.operation.clone()).collect(),
            conflicts: Vec::new(),
            stamp: 0,
        };
        let changes = changes(iter::once(&item));
        let line = |change: &PathChange| {
            let (from, to) = sides(&changes, change);
            Line { from, to, is_folder: change.is_folder }
        };
        changes.iter().map(line).collect()
    });
    titles.collect()
}

/// The outermost folder that something is moved into. `None` for what is no move.
fn folder(operation: &JournaledOperation) -> Option<&OsStr> {
    match &operation.operation {
        RenameOperation::Move { to, .. } => to.iter().next(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::{ItemRef, MovieId, RenameOperationId, RootId};

    use super::*;

    #[test]
    fn a_run_reads_like_its_preview() {
        let step = |id, from: &str, to: &str, done| JournaledOperation {
            id: RenameOperationId(id),
            item: ItemRef::Movie(MovieId(1)),
            also: Vec::new(),
            root_id: RootId(1),
            operation: RenameOperation::Move { from: from.into(), to: to.into() },
            done,
        };
        let run = [
            step(1, "heat.1995", "Heat (1995)", true),
            step(2, "Heat (1995)/heat.mkv", "Heat (1995)/Heat (1995).mkv", true),
            step(3, "up.2009", "Up (2009)", false),
        ];
        let line = |from: &str, to: &str, is_folder| Line { from: from.into(), to: to.into(), is_folder };
        let heat = [line("heat.1995", "Heat (1995)", true), line("heat.mkv", "Heat (1995).mkv", false)];
        assert_eq!(first(RenameRunState::Finished, &run), Some(heat[1].clone()));
        assert_eq!(lines(RenameRunState::Finished, &run), heat, "what failed did not happen");
        assert_eq!(lines(RenameRunState::Undone, &run).len(), 3);
    }
}
