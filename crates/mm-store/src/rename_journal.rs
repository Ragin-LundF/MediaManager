//! The journal of renames. It is written before the first file moves, so an interrupted run can be undone.

use std::path::Path;

use mm_domain::ids::{LibraryId, RenameOperationId, RenameRunId, RootId, Timestamp};
use mm_domain::rename::{JournaledOperation, RenameOperation, RenamePlan, RenameRun, RenameRunState};
use rusqlite::{Transaction, params};

use crate::sql::{Json, json, path_text};
use crate::{Result, Store};

impl Store {
    /// Writes down what a rename is about to do. Items with conflicts are left out, because they must not run. The
    /// journal is safely on disk when this returns.
    pub fn begin_rename(&self, plan: &RenamePlan, started: Timestamp) -> Result<RenameRunId> {
        self.write_durably(|tx| {
            tx.execute(
                "INSERT INTO rename_runs (started, state) VALUES (?1, ?2)",
                params![started.0, Json(RenameRunState::Open)],
            )?;
            let run = RenameRunId(tx.last_insert_rowid());
            let mut statement = tx.prepare_cached(
                "INSERT INTO rename_operations (run_id, root_id, item, also, operation) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for item in plan.items.iter().filter(|item| item.conflicts.is_empty()) {
                for operation in &item.operations {
                    let (owner, also) = (Json(item.item), Json(&item.also));
                    statement.execute(params![run.0, item.root_id.0, owner, also, Json(operation)])?;
                }
            }
            Ok(run)
        })
    }

    /// Notes operations as done, or as taken back by an undo.
    pub fn mark_rename_operations(&self, operations: &[RenameOperationId], done: bool) -> Result<()> {
        self.write(|tx| {
            let mut statement = tx.prepare_cached("UPDATE rename_operations SET done = ?1 WHERE id = ?2")?;
            for operation in operations {
                statement.execute(params![done, operation.0])?;
            }
            Ok(())
        })
    }

    /// Notes one operation as done or taken back, and gives the files and folders it moved their new paths in the same
    /// step. The disk must hold them at the new place already.
    pub fn note_rename_operation(&self, operation: RenameOperationId, done: bool) -> Result<()> {
        self.write(|tx| {
            let (root, operation_kind, was_done) = tx
                .prepare_cached("SELECT root_id, operation, done FROM rename_operations WHERE id = ?1")?
                .query_row([operation.0], |row| {
                    Ok((RootId(row.get("root_id")?), json(row, "operation")?, row.get::<_, bool>("done")?))
                })?;
            if let RenameOperation::Move { from, to } = operation_kind
                && was_done != done
            {
                let (from, to) = if done { (from, to) } else { (to, from) };
                move_paths(tx, root, path_text(&from)?, path_text(&to)?)?;
            }
            tx.prepare_cached("UPDATE rename_operations SET done = ?1 WHERE id = ?2")?
                .execute(params![done, operation.0])?;
            Ok(())
        })
    }

    pub fn set_rename_run_state(&self, run: RenameRunId, state: RenameRunState) -> Result<()> {
        self.write_durably(|tx| {
            tx.execute("UPDATE rename_runs SET state = ?1 WHERE id = ?2", params![Json(state), run.0])?;
            Ok(())
        })
    }

    /// The rename history, newest first. Runs whose libraries are gone cannot be undone and are left out.
    pub fn rename_runs(&self) -> Result<Vec<RenameRun>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached(
                "SELECT r.id, r.started, r.state, MIN(l.library_id) AS library, COUNT(DISTINCT o.item) AS item_count,
                        COUNT(DISTINCT COALESCE(json_object('kind', 'show', 'id', e.show_id), o.item)) AS title_count,
                        SUM(o.operation ->> '$.kind' = 'move') AS move_count
                 FROM rename_runs r JOIN rename_operations o ON o.run_id = r.id
                 JOIN library_roots l ON l.id = o.root_id
                 LEFT JOIN episodes e ON o.item ->> '$.kind' = 'episode' AND e.id = o.item ->> '$.id'
                 GROUP BY r.id ORDER BY r.id DESC",
            )?;
            let runs = statement.query_map([], |row| {
                Ok(RenameRun {
                    id: RenameRunId(row.get("id")?),
                    started: Timestamp(row.get("started")?),
                    state: json(row, "state")?,
                    library_id: LibraryId(row.get("library")?),
                    item_count: row.get("item_count")?,
                    title_count: row.get("title_count")?,
                    move_count: row.get("move_count")?,
                })
            })?;
            Ok(runs.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// The operations of a run in the order they run; an undo goes backwards.
    pub fn rename_operations(&self, run: RenameRunId) -> Result<Vec<JournaledOperation>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached("SELECT * FROM rename_operations WHERE run_id = ?1 ORDER BY id")?;
            let operations = statement.query_map([run.0], |row| {
                Ok(JournaledOperation {
                    id: RenameOperationId(row.get("id")?),
                    item: json(row, "item")?,
                    also: json(row, "also")?,
                    root_id: RootId(row.get("root_id")?),
                    operation: json(row, "operation")?,
                    done: row.get("done")?,
                })
            })?;
            Ok(operations.collect::<rusqlite::Result<_>>()?)
        })
    }
}

impl Store {
    /// Gives a file that was moved outside of a rename its new path. The disk must hold it there already.
    pub fn move_file(&self, root: RootId, from: &Path, to: &Path) -> Result<()> {
        self.write(|tx| move_paths(tx, root, path_text(from)?, path_text(to)?))
    }
}

/// Gives a file, or a folder with everything in it, another path in all tables.
fn move_paths(tx: &Transaction<'_>, root: RootId, from: &str, to: &str) -> Result<()> {
    // One statement per condition: with OR, SQLite reads the whole table instead of using the index. '0' comes right
    // after '/', so the range holds exactly what is below the folder.
    let itself = "{path} = {at}";
    let below = "{path} > {at} || '/' AND {path} < {at} || '0'";
    let condition = |template: &str, column: &str, at: &str| template.replace("{path}", column).replace("{at}", at);
    // Nothing was at the target on the disk, so what the library remembers there is long gone.
    for part in [itself, below] {
        tx.prepare_cached(&format!(
            "DELETE FROM media_files WHERE root_id = ?1 AND {} AND NOT ({} OR {})",
            condition(part, "path", "?3"),
            condition(itself, "path", "?2"),
            condition(below, "path", "?2"),
        ))?
        .execute(params![root.0, from, to])?;
    }
    let update = |table: &str, column: &str, part: &str| -> Result<usize> {
        let sql = format!(
            "UPDATE {table} SET {column} = ?3 || substr({column}, length(?2) + 1) WHERE root_id = ?1 AND {}",
            condition(part, column, "?2")
        );
        Ok(tx.prepare_cached(&sql)?.execute(params![root.0, from, to])?)
    };
    update("media_files", "path", itself)?;
    // Only a folder with files can be the one of a movie or show.
    if update("media_files", "path", below)? > 0 {
        for table in ["movies", "shows"] {
            update(table, "folder", itself)?;
            update(table, "folder", below)?;
        }
    }
    Ok(())
}
