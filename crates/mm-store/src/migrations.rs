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
    include_str!("schema/007_times_of_ratings.sql"),
    include_str!("schema/008_movies_sorted_by_hand.sql"),
    include_str!("schema/009_folders_before_renames.sql"),
    include_str!("schema/010_rename_profiles_and_swapped_files.sql"),
    include_str!("schema/011_missing_files_of_renames.sql"),
    include_str!("schema/012_episode_orders.sql"),
    include_str!("schema/013_kinds_of_folders.sql"),
];

pub fn run(connection: &mut Connection) -> Result<()> {
    run_scripts(connection, MIGRATIONS)
}

/// The version of an existing database that has scripts still to come.
pub fn outdated(connection: &Connection) -> Result<Option<usize>> {
    Ok(Some(version(connection)?).filter(|found| (1..MIGRATIONS.len()).contains(found)))
}

pub fn version(connection: &Connection) -> Result<usize> {
    Ok(connection.query_row("SELECT user_version FROM pragma_user_version", [], |row| {
        row.get::<_, u32>(0).map(|version| version as usize)
    })?)
}

/// A database without content as an app of that version made it.
pub fn empty(version: usize) -> Result<Connection> {
    let scripts = MIGRATIONS.get(..version);
    let scripts = scripts.ok_or(Error::NewerSchema { found: version, supported: MIGRATIONS.len() })?;
    let mut connection = Connection::open_in_memory()?;
    run_scripts(&mut connection, scripts)?;
    Ok(connection)
}

/// Makes a file like [`empty`].
#[cfg(test)]
pub fn fill(path: &std::path::Path, version: usize) {
    run_scripts(&mut Connection::open(path).unwrap(), &MIGRATIONS[..version]).unwrap();
}

fn run_scripts(connection: &mut Connection, scripts: &[&str]) -> Result<()> {
    // The version is read inside the write transaction, so two starting apps cannot apply a script twice.
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found = version(&transaction)?;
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
    fn a_show_of_an_old_library_keeps_its_order() {
        let mut connection = Connection::open_in_memory().unwrap();
        run_scripts(&mut connection, &MIGRATIONS[..11]).unwrap();
        let old = "PRAGMA foreign_keys = OFF;
            INSERT INTO shows (id, library_id, root_id, folder, episode_order, added, search_text, locked, metadata)
            VALUES (7, 1, 1, 'Tidewatch', '\"dvd\"', 5, '', '{}',
                '{\"title\":\"Tidewatch\",\"genres\":[],\"tags\":[],\"ids\":[]}');
            INSERT INTO episodes (id, show_id, numbers, added, watched, play_count, locked, metadata)
            VALUES (8, 7, '{\"dvd\":{\"season\":1,\"episode\":2}}', 5, 1, 1, '{}', '{\"title\":\"\",\"ids\":[]}')";
        connection.execute_batch(old).unwrap();
        run(&mut connection).unwrap();
        let show = "SELECT episode_order, alternative_order FROM shows WHERE id = 7";
        let show =
            connection.query_row(show, [], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)));
        assert_eq!(show.unwrap(), ("\"dvd\"".to_owned(), None));
        let numbers: String =
            connection.query_row("SELECT numbers FROM episodes WHERE id = 8", [], |row| row.get(0)).unwrap();
        let numbers: mm_domain::tv::EpisodeNumbers = serde_json::from_str(&numbers).unwrap();
        assert_eq!((numbers.dvd.map(|number| number.episode), numbers.alternative), (Some(2), None));
    }

    #[test]
    fn libraries_keep_their_templates_and_choose_no_rename_profile() {
        let mut connection = Connection::open_in_memory().unwrap();
        run_scripts(&mut connection, &MIGRATIONS[..9]).unwrap();
        let old = r#"{"templates":{"movie_file":"${title}"}}"#;
        let insert = "INSERT INTO libraries (name, kind, color, icon, metadata_language, profile)
                      VALUES ('Films', '\"movies\"', 'teal', 'film', 'de', ?1)";
        connection.execute(insert, [old]).unwrap();
        run(&mut connection).unwrap();
        let read = |row: &rusqlite::Row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<u32>>(1)?));
        let (profile, chosen) =
            connection.query_row("SELECT profile, rename_profile FROM libraries", [], read).unwrap();
        assert_eq!((profile.as_str(), chosen), (old, None));
        let profile: mm_domain::profile::Profile = serde_json::from_str(&profile).unwrap();
        assert_eq!(profile.templates.movie_file, "${title}");
        assert!(profile.templates.unwanted_files.is_empty() && !profile.kodi_episode_nfos);
    }

    #[test]
    fn only_new_scripts_run_and_a_broken_one_changes_nothing() {
        let first = "CREATE TABLE a (x INTEGER);";
        let mut connection = Connection::open_in_memory().unwrap();
        run_scripts(&mut connection, &[first]).unwrap();

        let broken = "CREATE TABLE b (x INTEGER); INSERT INTO nowhere VALUES (1);";
        run_scripts(&mut connection, &[first, broken]).unwrap_err();
        assert_eq!(version(&connection).unwrap(), 1);
        assert!(!connection.table_exists(None, "b").unwrap());

        run_scripts(&mut connection, &[first, "CREATE TABLE b (x INTEGER);"]).unwrap();
        assert_eq!(version(&connection).unwrap(), 2);
    }
}
