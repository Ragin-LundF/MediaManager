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
    include_str!("schema/014_music.sql"),
    include_str!("schema/015_damaged_videos.sql"),
    include_str!("schema/016_music_matches.sql"),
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
    fn a_filled_library_gets_room_for_music_and_loses_nothing() {
        let mut connection = Connection::open_in_memory().unwrap();
        run_scripts(&mut connection, &MIGRATIONS[..13]).unwrap();
        let old = r#"INSERT INTO libraries (id, name, kind, color, icon, metadata_language, profile)
                VALUES (1, 'Films', '"movies"', 'teal', 'film', 'de', '{}');
            INSERT INTO library_roots (id, library_id, path) VALUES (2, 1, '/films');
            INSERT INTO movies (id, library_id, root_id, folder, layout, added, watched, play_count, search_text,
                    locked, metadata)
                VALUES (3, 1, 2, 'Tidewatch', '"own_folder"', 5, 0, 0, '', '{}',
                    '{"title":"Tidewatch","genres":[],"tags":[],"ids":[]}');
            INSERT INTO media_files (id, root_id, movie_id, path, role, size, modified, missing)
                VALUES (4, 2, 3, 'Tidewatch/a.mkv', '"video"', 9, 7, 0), (5, 2, NULL, 'b.nfo', '"nfo"', 1, 7, 0);"#;
        connection.execute_batch(old).unwrap();
        run(&mut connection).unwrap();
        let files = "SELECT COUNT(*), SUM(movie_id), COUNT(COALESCE(artist_id, album_id, track_id)) FROM media_files";
        let read = |row: &rusqlite::Row| Ok((row.get(0)?, row.get(1)?, row.get(2)?));
        assert_eq!(connection.query_row(files, [], read).unwrap(), (2, 3, 0));
        let title = "SELECT metadata ->> '$.title' FROM movies WHERE id = 3";
        assert_eq!(connection.query_row(title, [], |row| row.get::<_, String>(0)).unwrap(), "Tidewatch");
        let broken = connection.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap();
        assert!(!broken);
    }

    #[test]
    fn the_videos_of_an_old_library_are_judged_without_reading_them_again() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.db");
        fill(&path, 14);
        let old = r#"INSERT INTO libraries (id, name, kind, color, icon, metadata_language, profile)
                VALUES (1, 'Films', '"movies"', 'teal', 'film', 'de', '{}');
            INSERT INTO library_roots (id, library_id, path) VALUES (2, 1, '/films');
            INSERT INTO movies (id, library_id, root_id, folder, layout, added, watched, play_count, search_text,
                    locked, metadata)
                VALUES (3, 1, 2, 'Tidewatch', '"own_folder"', 5, 1, 4, '', '{}',
                    '{"title":"Tidewatch","genres":[],"tags":[],"ids":[],"runtime_minutes":100}');
            INSERT INTO media_files (id, root_id, movie_id, path, role, size, modified, version, missing, info)
                VALUES (4, 2, 3, 'Tidewatch/a.mkv', '"video"', 9, 7, '1080p', 0,
                        '{"container":"mkv","duration_secs":1800,"video":{"codec":"hevc","width":1920,"height":1080}}'),
                    (5, 2, 3, 'Tidewatch/b.mkv', '"video"', 9, 7, '720p', 0,
                        '{"container":"mkv","duration_secs":5900,"video":{"codec":"hevc","width":1280,"height":720}}'),
                    (6, 2, 3, 'Tidewatch/c.mkv', '"video"', 9, 7, NULL, 0, '{"container":"mkv","video":null}'),
                    (7, 2, 3, 'Tidewatch/d.mkv', '"video"', 0, 7, NULL, 0, NULL),
                    (8, 2, 3, 'Tidewatch/e.mkv', '"video"', 9, 7, NULL, 0, NULL);"#;
        Connection::open(&path).unwrap().execute_batch(old).unwrap();

        let store = crate::Store::open(&path).unwrap();
        let suspects = store.suspicious_movies(None, None).unwrap();
        let mut found: Vec<_> = suspects
            .iter()
            .map(|file| (file.file.0, file.size == 0, file.has_no_video, file.runtime == crate::Runtime::Short))
            .collect();
        found.sort_unstable();
        assert_eq!(found, [(4, false, false, true), (6, false, true, false), (7, true, false, false)]);
        // Nothing is lost, and only what waited before waits for `ffprobe`.
        let row = store.movie_rows(None).unwrap().remove(0);
        assert_eq!((row.title.as_str(), row.watched, row.size), ("Tidewatch", true, 36));
        let library = mm_domain::ids::LibraryId(1);
        let waiting: Vec<_> = store.unprobed_videos(library).unwrap().into_iter().map(|(file, _)| file.0).collect();
        assert_eq!(waiting, [7, 8]);
        assert_eq!(store.known_files(library).unwrap().len(), 5);
    }

    #[test]
    fn filled_music_gets_room_for_matches_and_loses_nothing() {
        use mm_domain::ids::{AlbumId, ArtistId, ItemRef};
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.db");
        fill(&path, 15);
        let old = r#"INSERT INTO libraries (id, name, kind, color, icon, metadata_language, profile)
                VALUES (1, 'Songs', '"music"', 'teal', 'music', 'de', '{}');
            INSERT INTO library_roots (id, library_id, path) VALUES (2, 1, '/songs');
            INSERT INTO artists (id, library_id, added, locked, metadata) VALUES (3, 1, 5, '{}', '{"name":"Foxes"}');
            INSERT INTO albums (id, library_id, artist_id, root_id, folder, tag_problems, added, locked, metadata)
                VALUES (4, 1, 3, 2, 'Foxes/Dawn', '[]', 5, '{}', '{"title":"Dawn","review":"Mine."}');
            INSERT INTO tracks (id, root_id, album_id, title, tags) VALUES (6, 2, 4, 'Sunrise', '{}');
            INSERT INTO media_files (id, root_id, track_id, path, role, size, modified, missing)
                VALUES (7, 2, 6, 'Foxes/Dawn/1.flac', '"audio"', 9, 7, 0);"#;
        Connection::open(&path).unwrap().execute_batch(old).unwrap();

        let store = crate::Store::open(&path).unwrap();
        let album = store.album(AlbumId(4)).unwrap().unwrap();
        assert_eq!((album.metadata.title.as_str(), album.metadata.review.as_deref()), ("Dawn", Some("Mine.")));
        assert_eq!(store.artist(ArtistId(3)).unwrap().unwrap().metadata.name, "Foxes");
        assert_eq!(store.tracks(album.id).unwrap()[0].files.len(), 1);
        let item = ItemRef::Album(album.id);
        assert!(!store.needs_review(item).unwrap());
        store.add_waiting_matches(&[item], "{}").unwrap();
        assert_eq!(store.waiting_matches().unwrap().len(), 1);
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
