//! Copies of the database: for the user, once a week, and before a new version of the app changes it for good.

use std::collections::BTreeSet;
use std::fs;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension};

use crate::{Error, Result, Store, migrations};

/// Where the copies are that the app makes by itself, beside the database.
pub const FOLDER: &str = "backups";
/// Copies of a kind that stay.
const KEPT: usize = 3;
const BEFORE_UPDATE: &str = "before-update-v";
/// Of what is beside the database in a backup. A few hundred saved views are some KB.
const LARGEST_LOOKS: i64 = 4 * 1024 * 1024;
const LOOKS_TABLE: &str = "CREATE TABLE backup (looks TEXT NOT NULL)";

impl Store {
    /// Writes a copy of this moment to `target` and replaces what is there. Nobody has to wait meanwhile. `looks` is a
    /// text of the app that goes along.
    pub fn back_up(&self, target: &Path, looks: Option<&str>) -> Result<()> {
        copy(&self.path, target, looks)
    }

    /// Changes with everything in the database but the settings and the history of renames.
    pub fn fingerprint(&self) -> Result<u64> {
        self.read(|tx| content(tx, "name <> 'settings' AND name NOT GLOB 'rename_*'"))
    }

    /// Whether the backup at `path` holds all of this already, with the same `looks`.
    pub fn is_backed_up_in(&self, path: &Path, looks: &str) -> Result<bool> {
        let backup =
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        let its_looks: String = backup.query_row("SELECT looks FROM backup", [], |row| row.get(0))?;
        let all = "name <> 'backup'";
        Ok(its_looks == looks && content(&backup, all)? == self.read(|tx| content(tx, all))?)
    }
}

/// Changes with everything in the tables that fit `condition`.
fn content(connection: &Connection, condition: &str) -> Result<u64> {
    let mut names = connection.prepare(&format!(
        "SELECT name FROM sqlite_schema
         WHERE type = 'table' AND name NOT GLOB 'sqlite_*' AND {condition} ORDER BY name"
    ))?;
    let names: Vec<String> = names.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut hasher = DefaultHasher::new();
    for name in names {
        name.hash(&mut hasher);
        let mut statement = connection.prepare(&format!("SELECT * FROM {name}"))?;
        let columns = statement.column_count();
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            for column in 0..columns {
                match row.get_ref(column)? {
                    ValueRef::Null => 0_u8.hash(&mut hasher),
                    ValueRef::Integer(value) => (1_u8, value).hash(&mut hasher),
                    ValueRef::Real(value) => (2_u8, value.to_bits()).hash(&mut hasher),
                    ValueRef::Text(value) | ValueRef::Blob(value) => (3_u8, value).hash(&mut hasher),
                }
            }
        }
    }
    Ok(hasher.finish())
}

/// Makes a database fit for use that somebody could have changed: nothing of it is trusted before it is checked. Gives
/// its content, and the looks if it is a backup of the user. The file is changed, so it must be a copy.
///
/// # Errors
/// [`Error::UnusableBackup`], [`Error::NewerSchema`], or [`Error::Copy`] when the drive is full or locked.
pub fn open_backup(path: &Path) -> Result<(Store, Option<String>)> {
    let unusable = |error: Error| match error {
        error if error.is_of_drive() => Error::Copy(io::Error::other(error)),
        // Nobody asked for an update; the backup is only made ready.
        Error::BeforeUpdate(cause) => Error::Copy(cause),
        Error::Sqlite(error) => {
            tracing::warn!(%error, "a backup cannot be used");
            Error::UnusableBackup
        }
        error => error,
    };
    let looks = check(path).map_err(unusable)?;
    let store = Store::open(path).map_err(unusable)?;
    Ok((store, looks))
}

/// Puts everything into the one file, so that it can be moved. Nobody else may use the database.
pub fn settle(path: &Path) -> Result<()> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let mode: String = connection.query_row("PRAGMA journal_mode = delete", [], |row| row.get(0))?;
    drop(connection);
    // The next database at this place would get the changes that are left.
    if mode != "delete" || beside(path, "-wal").exists() { Err(Error::InUse) } else { Ok(()) }
}

/// Removes the oldest copies of the kind that was just `made`: files whose names differ from it in digits only.
pub fn keep_latest(made: &Path) {
    let name_of = |path: &Path| path.file_name().and_then(|name| name.to_str()).map(str::to_owned);
    let (Some(folder), Some(made)) = (made.parent(), name_of(made)) else { return };
    let Ok(entries) = fs::read_dir(folder) else { return };
    let is_other_of_kind = |path: &PathBuf| {
        let is_like = |(a, b): (char, char)| a == b || a.is_ascii_digit() && b.is_ascii_digit();
        name_of(path)
            .is_some_and(|name| name != made && name.len() == made.len() && name.chars().zip(made.chars()).all(is_like))
    };
    let entries = entries.filter_map(|entry| Some(entry.ok()?.path()));
    let mut others: Vec<PathBuf> = entries.filter(is_other_of_kind).collect();
    others.sort();
    others.truncate((others.len() + 1).saturating_sub(KEPT));
    for file in others {
        if let Err(error) = fs::remove_file(&file) {
            tracing::warn!(%error, "an old copy of the database stays");
        }
    }
}

/// Migrations cannot be taken back, so without this copy there is none.
pub(crate) fn before_update(database: &Path, version: usize) -> Result<()> {
    let folder = database.parent().unwrap_or(Path::new("")).join(FOLDER);
    fs::create_dir_all(&folder).map_err(Error::BeforeUpdate)?;
    let made = folder.join(format!("{BEFORE_UPDATE}{version:03}.db"));
    copy(database, &made, None).map_err(|error| match error {
        Error::Sqlite(rusqlite::Error::SqliteFailure(cause, _))
            if matches!(cause.code, ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) =>
        {
            error
        }
        Error::Copy(cause) => Error::BeforeUpdate(cause),
        // Not the fault of the database.
        error => Error::BeforeUpdate(io::Error::other(error)),
    })?;
    keep_latest(&made);
    Ok(())
}

fn copy(database: &Path, target: &Path, looks: Option<&str>) -> Result<()> {
    let unfinished = beside(target, ".partial");
    let result =
        write_copy(database, &unfinished, looks).and_then(|()| fs::rename(&unfinished, target).map_err(Error::Copy));
    if result.is_err() {
        let _ = fs::remove_file(&unfinished);
    }
    result
}

fn write_copy(database: &Path, target: &Path, looks: Option<&str>) -> Result<()> {
    // From a crash. SQLite refuses a file that is not empty.
    if target.exists() {
        fs::remove_file(target).map_err(Error::Copy)?;
    }
    let source =
        Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    let name = target.to_str().ok_or_else(|| Error::PathNotUnicode(target.to_owned()))?;
    source.execute("VACUUM INTO ?1", [name])?;
    if let Some(looks) = looks {
        let copy = Connection::open(target)?;
        copy.execute_batch(LOOKS_TABLE)?;
        copy.execute("INSERT INTO backup VALUES (?1)", [looks])?;
    }
    fs::File::open(target).and_then(|file| file.sync_all()).map_err(Error::Copy)
}

fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    name.into()
}

/// Takes the looks out of the file. Before that nothing is written, as this could start triggers that are not ours.
fn check(path: &Path) -> Result<Option<String>> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    connection.pragma_update(None, "trusted_schema", false)?;
    connection.pragma_update(None, "query_only", true)?;
    let version = migrations::version(&connection)?;
    if version == 0 || schema(&connection)? != schema(&migrations::empty(version)?)? {
        return Err(Error::UnusableBackup);
    }
    let sound: String = connection.query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))?;
    if sound != "ok" {
        return Err(Error::UnusableBackup);
    }
    if !connection.table_exists(None, "backup")? {
        return Ok(None);
    }
    let query = "SELECT looks FROM backup WHERE typeof(looks) = 'text' AND length(looks) <= ?1";
    let looks = connection.query_row(query, [LARGEST_LOOKS], |row| row.get(0)).optional()?;
    connection.pragma_update(None, "query_only", false)?;
    connection.execute_batch("DROP TABLE backup")?;
    Ok(looks)
}

/// Everything a database is made of, with the code of its triggers: type, name, table and SQL. The table of the looks is
/// left out if it is as [`copy`] makes it.
fn schema(connection: &Connection) -> Result<BTreeSet<[Option<String>; 4]>> {
    let mut query = connection
        .prepare("SELECT type, name, tbl_name, sql FROM sqlite_schema WHERE name <> 'backup' OR sql IS NOT ?1")?;
    let parts = query.query_map([LOOKS_TABLE], |row| Ok([row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?]))?;
    Ok(parts.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_database_is_copied_before_it_changes_and_only_the_latest_copies_stay() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.db");
        let copies = || {
            let files = fs::read_dir(folder.path().join(FOLDER)).unwrap();
            let mut files: Vec<_> = files.map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
            files.sort();
            files
        };
        for version in 5..=8 {
            let _ = fs::remove_file(&path);
            migrations::fill(&path, version);
            Connection::open(&path)
                .unwrap()
                .execute_batch("INSERT INTO movie_sets (name, ids, locked) VALUES ('Numbers', '[]', '{}')")
                .unwrap();
            drop(Store::open(&path).unwrap());
        }
        assert_eq!(copies(), ["before-update-v006.db", "before-update-v007.db", "before-update-v008.db"]);
        drop(Store::open(&path).unwrap());
        assert_eq!(copies().len(), 3, "nothing new to migrate");

        // It is as it was, and can be used as a backup.
        let copy = folder.path().join(FOLDER).join("before-update-v006.db");
        let old = Connection::open(&copy).unwrap();
        assert_eq!(migrations::version(&old).unwrap(), 6);
        drop(old);
        let (store, looks) = open_backup(&copy).unwrap();
        assert_eq!((store.movie_sets().unwrap().len(), looks), (1, None));
    }

    #[test]
    fn a_library_from_before_the_kinds_of_folders_opens_and_restores() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.db");
        migrations::fill(&path, 12);
        let insert = "INSERT INTO libraries (name, kind, color, icon, metadata_language)
                      VALUES ('Films', '\"movies\"', 'teal', 'film', 'de')";
        Connection::open(&path).unwrap().execute_batch(insert).unwrap();
        drop(Store::open(&path).unwrap());
        let (restored, _) = open_backup(&folder.path().join(FOLDER).join("before-update-v012.db")).unwrap();
        for store in [Store::open(&path).unwrap(), restored] {
            let library = store.libraries().unwrap().remove(0);
            assert_eq!((library.name.as_str(), store.known_folders(library.id).unwrap()), ("Films", vec![]));
        }
    }

    #[test]
    fn without_room_for_the_copy_nothing_is_migrated() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.db");
        migrations::fill(&path, 5);
        fs::write(folder.path().join(FOLDER), "in the way").unwrap();
        assert!(matches!(Store::open(&path), Err(Error::BeforeUpdate(_))));
        assert_eq!(migrations::version(&Connection::open(&path).unwrap()).unwrap(), 5);
    }

    #[cfg(unix)]
    #[test]
    fn a_locked_folder_is_not_the_fault_of_the_library_or_the_backup() {
        use std::os::unix::fs::PermissionsExt as _;

        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.db");
        migrations::fill(&path, 5);
        let copies = folder.path().join(FOLDER);
        fs::create_dir(&copies).unwrap();
        let allow = |path: &Path, mode| fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        allow(&copies, 0o500);
        let (opened, restored) = (Store::open(&path), open_backup(&path));
        allow(&copies, 0o700);
        assert!(matches!(opened, Err(Error::BeforeUpdate(_))), "{opened:?}");
        assert!(matches!(restored, Err(Error::Copy(_))), "{restored:?}");

        allow(&path, 0o000);
        let (opened, restored) = (Store::open(&path), open_backup(&path));
        allow(&path, 0o600);
        assert!(opened.unwrap_err().is_of_drive());
        assert!(matches!(restored, Err(Error::Copy(_))), "{restored:?}");

        let other = Connection::open(&path).unwrap();
        other.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let waiting = Connection::open(&path).unwrap();
        waiting.busy_timeout(std::time::Duration::ZERO).unwrap();
        assert!(matches!(migrations::version(&waiting), Err(Error::InUse)));
        drop((other, waiting));

        fs::write(&path, "no database at all").unwrap();
        assert!(!Store::open(&path).unwrap_err().is_of_drive());
        assert!(matches!(open_backup(&path), Err(Error::UnusableBackup)));
    }

    #[test]
    fn a_backup_with_anything_that_is_not_ours_is_refused_as_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let own = folder.path().join("library.db");
        drop(Store::open(&own).unwrap());
        let foreign = [
            "DROP TRIGGER movies_rated;
             CREATE TRIGGER movies_rated AFTER UPDATE OF user_rating ON movies BEGIN DELETE FROM settings; END",
            "DROP TRIGGER movies_rated; CREATE TRIGGER movies_rated AFTER INSERT ON settings BEGIN SELECT 1; END",
            "CREATE TRIGGER extra AFTER INSERT ON settings BEGIN SELECT 1; END",
            "CREATE TRIGGER extra AFTER INSERT ON backup BEGIN SELECT 1; END",
            "CREATE VIEW extra AS SELECT 1",
            "ALTER TABLE settings ADD COLUMN extra TEXT GENERATED ALWAYS AS (upper(value))",
            "DROP TABLE backup; CREATE TABLE backup (looks TEXT NOT NULL DEFAULT (random()))",
            "",
        ];
        for change in foreign {
            let path = folder.path().join("backup");
            copy(&own, &path, Some("{}")).unwrap();
            Connection::open(&path).unwrap().execute_batch(change).unwrap();
            let before = fs::read(&path).unwrap();
            let is_refused = matches!(open_backup(&path), Err(Error::UnusableBackup));
            assert_eq!(is_refused, !change.is_empty(), "{change}");
            assert!(!is_refused || fs::read(&path).unwrap() == before, "it was written to: {change}");
        }
    }

    #[test]
    fn only_own_copies_make_room_and_never_the_new_one() {
        let folder = tempfile::tempdir().unwrap();
        let own = ["20240101-000000", "20240102-000000", "20240103-000000", "20240104-000000"];
        let names = own.map(|time| format!("before-restore-{time}.db"));
        let of_user = ["before-restore-20230101-000000 good.db", "before-restore-mine.db", "before-restore-1.db"];
        for name in names.iter().map(String::as_str).chain(of_user) {
            fs::write(folder.path().join(name), "").unwrap();
        }
        // The clock went back.
        keep_latest(&folder.path().join(&names[0]));
        let left = |name: &str| folder.path().join(name).exists();
        assert!(of_user.iter().all(|name| left(name)));
        assert_eq!(names.each_ref().map(|name| left(name)), [true, false, true, true]);
    }
}
