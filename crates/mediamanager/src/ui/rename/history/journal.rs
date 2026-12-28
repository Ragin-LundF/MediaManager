//! What a past rename did, from its journal.

use std::ffi::OsStr;
use std::iter;

use mm_domain::rename::{ItemRename, JournaledOperation, RenameOperation, RenameRunState, missing_files};

use crate::app::i18n::t;

use super::super::list::LineKind;
use super::super::model::{PathChange, changes, sides};

/// An old and a new name, as the list shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub from: String,
    pub to: String,
    pub kind: LineKind,
}

/// What stands for the whole run: its first file.
pub fn first(state: RenameRunState, operations: &[JournaledOperation]) -> Option<Line> {
    let mut first_folder = None;
    for title in titles(state, operations) {
        if let Some(file) = title.iter().find(|line| line.kind != LineKind::Folder) {
            return Some(file.clone());
        }
        first_folder = first_folder.or_else(|| title.into_iter().next());
    }
    first_folder
}

/// Missing files come first.
pub fn lines(state: RenameRunState, operations: &[JournaledOperation]) -> Vec<Line> {
    let missing = missing_files(operations).into_iter().map(|names| Line {
        from: names.iter().map(|name| name.display().to_string()).collect::<Vec<_>>().join(", "),
        to: t("rename.is_missing").to_owned(),
        kind: LineKind::Missing,
    });
    missing.chain(titles(state, operations).into_iter().flatten()).collect()
}

/// The names of one title after the other. The journal does not name titles, but each one has a folder.
fn titles(state: RenameRunState, operations: &[JournaledOperation]) -> Vec<Vec<Line>> {
    // Other states have no marks to rely on: undone ones lost them, and a crash can lose the newest.
    let has_marks = state == RenameRunState::Finished;
    // The mark of a file in the Trash is always right.
    let ran = |operation: &JournaledOperation| {
        operation.done || !has_marks && !matches!(operation.operation, RenameOperation::Trash { .. })
    };
    let moves = operations.iter().filter(|operation| folder(operation).is_some() && ran(operation));
    let moves: Vec<&JournaledOperation> = moves.collect();
    let titles = moves.chunk_by(|a, b| a.root_id == b.root_id && folder(a) == folder(b)).map(|title| {
        let item = ItemRename {
            item: title[0].item,
            also: Vec::new(),
            root_id: title[0].root_id,
            operations: title.iter().map(|operation| operation.operation.clone()).collect(),
            conflicts: Vec::new(),
            stays: Vec::new(),
            stamp: 0,
        };
        let changes = changes(iter::once(&item));
        let line = |change: &PathChange| {
            let (from, to) = sides(&changes, change);
            Line { from, to, kind: if change.is_folder { LineKind::Folder } else { LineKind::File } }
        };
        let trash = item.operations.iter().filter_map(|operation| match operation {
            RenameOperation::Trash { path, .. } => Some(Line {
                from: path.file_name()?.to_string_lossy().into_owned(),
                to: t("rename.in_trash").to_owned(),
                kind: LineKind::Trash,
            }),
            _ => None,
        });
        changes.iter().map(line).chain(trash).collect()
    });
    titles.collect()
}

/// The outermost folder of what is moved. `None` for what only makes or removes a folder.
fn folder(operation: &JournaledOperation) -> Option<&OsStr> {
    match &operation.operation {
        RenameOperation::Move { to: path, .. } | RenameOperation::Trash { path, .. } => path.iter().next(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::{ItemRef, MovieId, RenameOperationId, RootId, Timestamp};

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
            missing: false,
        };
        let run = [
            step(1, "heat.1995", "Heat (1995)", true),
            step(2, "Heat (1995)/heat.mkv", "Heat (1995)/Heat (1995).mkv", true),
            step(3, "up.2009", "Up (2009)", false),
        ];
        let line = |from: &str, to: &str, kind| Line { from: from.into(), to: to.into(), kind };
        let heat =
            [line("heat.1995", "Heat (1995)", LineKind::Folder), line("heat.mkv", "Heat (1995).mkv", LineKind::File)];
        assert_eq!(first(RenameRunState::Finished, &run), Some(heat[1].clone()));
        assert_eq!(lines(RenameRunState::Finished, &run), heat, "what failed did not happen");
        assert_eq!(lines(RenameRunState::Undone, &run).len(), 3);

        let mut run = run.to_vec();
        let gone = RenameOperation::Trash { path: "Heat (1995)/a.txt".into(), size: 1, modified: Timestamp(1) };
        run.insert(2, JournaledOperation { operation: gone, ..run[1].clone() });
        let undone = lines(RenameRunState::Undone, &run);
        assert!(
            undone.iter().any(|line| line.kind == LineKind::Trash && line.from == "a.txt"),
            "it is still in the Trash"
        );
        run[1].missing = true;
        let first = lines(RenameRunState::Undone, &run).remove(0);
        assert_eq!(
            (first.kind, &*first.from),
            (LineKind::Missing, "Heat (1995)/heat.mkv, Heat (1995)/Heat (1995).mkv")
        );
        run[2].done = false;
        assert!(lines(RenameRunState::Undone, &run).iter().all(|line| line.kind != LineKind::Trash));
    }
}
