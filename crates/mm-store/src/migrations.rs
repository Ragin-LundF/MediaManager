use rusqlite::{Connection, TransactionBehavior};

use crate::{Error, Result};

/// The database version is the number of applied scripts. Released scripts never change; add a new one instead.
const MIGRATIONS: &[&str] = &[
    include_str!("schema/001_initial.sql"),
    include_str!("schema/002_damaged_files_and_shared_renames.sql"),
    include_str!("schema/003_items_by_folder.sql"),
    include_str!("schema/004_hidden_titles.sql"),
    include_str!("schema/005_unassigned_videos.sql"),
    include_str!("schema/006_lists_of_sets.sql"),
];

pub fn run(connection: &mut Connection) -> Result<()> {
    run_scripts(connection, MIGRATIONS)
}

fn run_scripts(connection: &mut Connection, scripts: &[&str]) -> Result<()> {
    // The version is read inside the write transaction, so two starting apps cannot apply a script twice.
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found: usize = transaction.query_row("SELECT user_version FROM pragma_user_version", [], |row| {
        row.get::<_, u32>(0).map(|version| version as usize)
    })?;
    if found > scripts.len() {
        return Err(Error::NewerSchema { found, supported: scripts.len() });
    }
    if found == scripts.len() {
        return Ok(());
    }
    for script in &scripts[found..] {
        transaction.execute_batch(script)?;
    }
    transaction.execute_batch(&format!("PRAGMA user_version = {}", scripts.len()))?;
    transaction.commit()?;
    tracing::info!(from = found, to = scripts.len(), "database migrated");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(connection: &Connection) -> u32 {
        connection.query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap()
    }

    #[test]
    fn an_old_library_gets_room_for_the_lists_of_its_sets() {
        let mut connection = Connection::open_in_memory().unwrap();
        run_scripts(&mut connection, &MIGRATIONS[..5]).unwrap();
        connection.execute_batch("INSERT INTO movie_sets (name, ids, locked) VALUES ('Numbers', '[]', '{}')").unwrap();
        run(&mut connection).unwrap();
        let count = |table: &str| {
            connection.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get::<_, u32>(0)).unwrap()
        };
        assert_eq!((count("movie_sets"), count("movie_set_lists")), (1, 0));
        let plan = "EXPLAIN QUERY PLAN SELECT id, metadata -> '$.ids' FROM movies";
        let plan: String = connection.query_row(plan, [], |row| row.get("detail")).unwrap();
        assert!(plan.contains("COVERING INDEX movies_ids"), "reading all metadata is slow: {plan}");
    }

    #[test]
    fn only_new_scripts_run_and_a_broken_one_changes_nothing() {
        let first = "CREATE TABLE a (x INTEGER);";
        let mut connection = Connection::open_in_memory().unwrap();
        run_scripts(&mut connection, &[first]).unwrap();

        let broken = "CREATE TABLE b (x INTEGER); INSERT INTO nowhere VALUES (1);";
        run_scripts(&mut connection, &[first, broken]).unwrap_err();
        assert_eq!(version(&connection), 1);
        assert!(!connection.table_exists(None, "b").unwrap());

        run_scripts(&mut connection, &[first, "CREATE TABLE b (x INTEGER);"]).unwrap();
        assert_eq!(version(&connection), 2);
    }
}
