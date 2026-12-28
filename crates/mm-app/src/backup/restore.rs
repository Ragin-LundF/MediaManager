use std::fs;
use std::path::{Path, PathBuf};

use mm_store::Store;
use mm_store::backup::{FOLDER, keep_latest, settle};
use time::OffsetDateTime;
use time::macros::format_description;

use super::{ACCEPTED, CHECKED, DATABASE, LOOKS_FILE, REFUSED, Restored, looks_of, remove};
use crate::consent::Consents;
use crate::offline::forget_id;
use crate::{Error, Result};

const BEFORE_RESTORE: &str = "before-restore-";
const DAMAGED: &str = "damaged-";

/// Exchanges the data for an accepted backup, if there is one. To be called while nobody uses the database.
pub fn restore(data: &Path, consents: &Consents) -> Option<Restored> {
    remove(&data.join(CHECKED));
    let accepted = data.join(ACCEPTED);
    if !accepted.is_dir() {
        return None;
    }
    // Before the data is there, or a command could run that the user allowed for the present data only.
    let result = consents.forget_commands().map_err(Error::DataFolder).and_then(|()| exchange(data, &accepted));
    Some(match result {
        Ok(()) => {
            remove(&accepted);
            tracing::info!("a backup was restored");
            Restored::Done
        }
        Err(error) => {
            tracing::error!(%error, "the backup was not restored");
            // Kept, but not tried again at every start.
            let refused = data.join(REFUSED);
            remove(&refused);
            if let Err(error) = fs::rename(&accepted, refused) {
                tracing::error!(%error, "the backup cannot be put away");
            }
            Restored::Failed
        }
    })
}

fn exchange(data: &Path, accepted: &Path) -> Result<()> {
    let (new, database) = (accepted.join(DATABASE), data.join(DATABASE));
    // Without it, the last start ended between the two files.
    if new.exists() {
        // The numbers of files begin anew, so the images of the offline library are not theirs any more.
        forget_id(data).map_err(Error::DataFolder)?;
        let is_kept = database.exists()
            && keep_present(data, &database)
                .inspect_err(|error| tracing::error!(%error, "the present database is damaged and put aside as it is"))
                .is_ok();
        let aside = if is_kept { Vec::new() } else { put_aside(data, &database)? };
        if let Err(error) = fs::rename(new, database) {
            put_back(aside);
            return Err(Error::DataFolder(error));
        }
    }
    let looks = accepted.join(LOOKS_FILE);
    if looks.exists()
        && let Err(error) = fs::rename(looks, data.join(LOOKS_FILE))
    {
        // The library is there; how it looks is not worth going back.
        tracing::warn!(%error, "the looks of the backup were not restored");
    }
    Ok(())
}

fn keep_present(data: &Path, database: &Path) -> Result<()> {
    let made = place_in_backups(data, BEFORE_RESTORE)?;
    Store::open(database)?.back_up(&made, Some(&looks_of(data)))?;
    keep_latest(&made);
    settle(database)?;
    Ok(())
}

/// Moves the files of a database away that cannot be opened. Gives the old and new places.
fn put_aside(data: &Path, database: &Path) -> Result<Vec<(PathBuf, PathBuf)>> {
    let place = place_in_backups(data, DAMAGED)?;
    let mut moved = Vec::new();
    // The database last: whatever is left beside a new one would be taken for its changes.
    for ending in ["-wal", "-shm", "-journal", ""] {
        let with_ending = |path: &Path| {
            let mut name = path.as_os_str().to_owned();
            name.push(ending);
            PathBuf::from(name)
        };
        let (from, to) = (with_ending(database), with_ending(&place));
        if !from.exists() {
            continue;
        }
        if let Err(error) = fs::rename(&from, &to) {
            put_back(moved);
            return Err(Error::DataFolder(error));
        }
        moved.push((from, to));
    }
    Ok(moved)
}

fn put_back(moved: Vec<(PathBuf, PathBuf)>) {
    for (from, to) in moved.into_iter().rev() {
        if let Err(error) = fs::rename(&to, &from) {
            tracing::error!(%error, path = %to.display(), "a file of the database stays aside");
        }
    }
}

fn place_in_backups(data: &Path, kind: &str) -> Result<PathBuf> {
    let backups = data.join(FOLDER);
    fs::create_dir_all(&backups).map_err(Error::DataFolder)?;
    let time = OffsetDateTime::now_utc().format(format_description!("[year][month][day]-[hour][minute][second]"));
    Ok(backups.join(format!("{kind}{}.db", time.unwrap_or_default())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_database_goes_aside_with_its_changes_and_can_come_back() {
        let folder = tempfile::tempdir().unwrap();
        let database = folder.path().join(DATABASE);
        let files = ["library.db", "library.db-shm", "library.db-wal"];
        for file in files {
            fs::write(folder.path().join(file), file).unwrap();
        }
        let is_there = |file: &str| fs::read_to_string(folder.path().join(file)).is_ok_and(|content| content == file);
        let moved = put_aside(folder.path(), &database).unwrap();
        assert!(files.iter().all(|file| !is_there(file)));
        assert_eq!(fs::read_dir(folder.path().join(FOLDER)).unwrap().count(), 3);
        put_back(moved);
        assert!(files.iter().all(|file| is_there(file)));
    }
}
