//! The journal of renames. It is written before the first file moves, so an interrupted run can be undone.

use mm_domain::ids::{RenameOperationId, RenameRunId, RootId, Timestamp};
use mm_domain::rename::{JournaledOperation, RenamePlan, RenameRun, RenameRunState};
use rusqlite::params;

use crate::sql::{Json, json};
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
                "SELECT r.id, r.started, r.state, COUNT(DISTINCT o.item) AS item_count
                 FROM rename_runs r JOIN rename_operations o ON o.run_id = r.id
                 GROUP BY r.id ORDER BY r.id DESC",
            )?;
            let runs = statement.query_map([], |row| {
                Ok(RenameRun {
                    id: RenameRunId(row.get("id")?),
                    started: Timestamp(row.get("started")?),
                    state: json(row, "state")?,
                    item_count: row.get("item_count")?,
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
