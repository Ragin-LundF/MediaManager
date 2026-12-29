//! A backup that the app makes by itself: at a start, when the last one is a week old and something has changed since.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mm_domain::ids::Timestamp;
use mm_files::drive_space;
use mm_store::backup::{FOLDER, keep_latest};
use time::PrimitiveDateTime;
use tokio::task::spawn_blocking;
use tokio::time::sleep;

use super::{DATABASE, looks_of, place_for_copy};
use crate::app::{Core, now};
use crate::{App, Error, Reply, Result};

/// In [`FOLDER`], so that these copies and the other ones never make room for each other.
const AUTO: &str = "auto";
const KIND: &str = "weekly-";
const WEEK: i64 = 7 * 24 * 60 * 60;
/// Stays free on the drive.
const RESERVE: u64 = 1024 * 1024 * 1024;

/// A backup the app has made by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeeklyBackup {
    pub path: PathBuf,
    pub time: Timestamp,
}

impl App {
    /// Makes the weekly backup if it is due, once nothing runs. Looks every `quiet` whether that is so, the first time
    /// after this time. A failure only goes to the log. To be called once, never for a library that can only be read.
    pub fn back_up_weekly(&self, quiet: Duration) {
        let core = self.core.clone();
        self.core.jobs.runtime().spawn(async move {
            loop {
                sleep(quiet).await;
                if core.jobs.is_closed() {
                    return;
                }
                if !core.jobs.is_running() {
                    break;
                }
            }
            let _ = spawn_blocking(move || {
                match back_up_if_due(&core, now(), |data| drive_space(data).map(|space| space.free)) {
                    Ok(true) => tracing::info!("the weekly backup is made"),
                    Ok(false) => {}
                    Err(error) => tracing::error!(%error, "the weekly backup was not made"),
                }
            })
            .await;
        });
    }

    /// Newest first. Those with a time in the future come last: the clock was wrong when they were made.
    pub fn weekly_backups(&self) -> Reply<Vec<WeeklyBackup>> {
        self.run(|core| Ok(made(&core.folder, now())))
    }
}

/// Whether there is a new one.
fn back_up_if_due(core: &Core, clock: Timestamp, free: impl FnOnce(&Path) -> io::Result<u64>) -> Result<bool> {
    let data = &core.folder;
    let made = made(data, clock);
    // One from the future says that the clock was wrong. It counts only while it is near, or there would be none for
    // years; and any near one counts, or there would be a new one at every start.
    if !core.store.settings()?.weekly_backup || made.iter().any(|backup| (backup.time.0 - clock.0).abs() < WEEK) {
        return Ok(false);
    }
    let looks = looks_of(data);
    let is_same = |last: &WeeklyBackup| {
        // One that cannot be read is no backup.
        core.store.is_backed_up_in(&last.path, &looks).unwrap_or_else(|error| {
            tracing::warn!(%error, "the last weekly backup cannot be read");
            false
        })
    };
    if made.first().is_some_and(is_same) {
        return Ok(false);
    }
    let size =
        ["", "-wal"].map(|ending| fs::metadata(data.join(format!("{DATABASE}{ending}"))).map_or(0, |it| it.len()));
    if free(data).map_err(Error::DataFolder)? < size.iter().sum::<u64>() + RESERVE {
        tracing::warn!("no weekly backup: the drive is almost full");
        return Ok(false);
    }
    let folder = data.join(FOLDER).join(AUTO);
    fs::create_dir_all(&folder).map_err(Error::DataFolder)?;
    // What is left of one that was cut off goes with the next start.
    let place = place_for_copy(data)?;
    let copy = place.path().join(DATABASE);
    core.store.back_up(&copy, Some(&looks))?;
    let target = folder.join(super::name_with_time(KIND, clock));
    fs::rename(copy, &target).map_err(Error::DataFolder)?;
    keep_latest(&target);
    Ok(true)
}

fn made(data: &Path, clock: Timestamp) -> Vec<WeeklyBackup> {
    let entries = fs::read_dir(data.join(FOLDER).join(AUTO)).into_iter().flatten().flatten();
    let mut made: Vec<_> = entries
        .filter_map(|entry| {
            let name = entry.file_name();
            let time = name.to_str()?.strip_prefix(KIND)?.strip_suffix(".db")?;
            if !entry.file_type().ok()?.is_file() {
                return None;
            }
            let time = PrimitiveDateTime::parse(time, super::NAME_TIME).ok()?.assume_utc().unix_timestamp();
            Some(WeeklyBackup { path: entry.path(), time: Timestamp(time) })
        })
        .collect();
    made.sort_unstable_by_key(|backup| (backup.time > clock, std::cmp::Reverse(backup.time)));
    made
}

#[cfg(test)]
mod tests {
    use mm_domain::library::{Library, LibraryKind};

    use super::*;
    use crate::settings::KeychainError;
    use crate::{Restored, SecretStore};

    /// 2027-01-15.
    const START: i64 = 1_800_000_000;
    const ROOM: u64 = 10 * RESERVE;

    struct NoSecrets;

    impl SecretStore for NoSecrets {
        fn get(&self, _: &str) -> std::result::Result<Option<String>, KeychainError> {
            Ok(None)
        }

        fn set(&self, _: &str, _: &str) -> std::result::Result<(), KeychainError> {
            Err(KeychainError)
        }

        fn remove(&self, _: &str) -> std::result::Result<(), KeychainError> {
            Err(KeychainError)
        }
    }

    fn open(folder: &Path) -> App {
        App::open_with_secrets(&folder.join("data"), &folder.join("config"), Box::new(NoSecrets)).unwrap().0
    }

    fn change(app: &App, name: &str) {
        let library = Library {
            id: mm_domain::ids::LibraryId::NEW,
            name: name.to_owned(),
            kind: LibraryKind::Movies,
            color: String::new(),
            icon: String::new(),
            roots: Vec::new(),
            metadata_language: "de".to_owned(),
            set_info_folder: None,
            profile: None,
            rename_profile: None,
        };
        app.core.store.save_library(&library).unwrap();
    }

    fn back_up(app: &App, day: i64) -> bool {
        back_up_if_due(&app.core, Timestamp(START + day * WEEK / 7), |_| Ok(ROOM)).unwrap()
    }

    fn days(app: &App, day: i64) -> Vec<i64> {
        made(&app.core.folder, Timestamp(START + day * WEEK / 7))
            .iter()
            .map(|backup| (backup.time.0 - START) * 7 / WEEK)
            .collect()
    }

    #[test]
    fn one_a_week_if_something_changed_and_the_fourth_removes_the_oldest() {
        let temp = tempfile::tempdir().unwrap();
        let app = open(temp.path());
        assert!(back_up(&app, 0), "there is none yet");
        change(&app, "A");
        assert!(!back_up(&app, 6));
        assert!(back_up(&app, 7));
        assert!(!back_up(&app, 30), "nothing changed");
        let mut settings = app.core.store.settings().unwrap();
        settings.ask_before_writing = false;
        app.core.store.save_settings(&settings).unwrap();
        assert!(back_up(&app, 31), "settings count");
        // A backup of the user, and one that was cut off.
        let auto = app.core.folder.join(FOLDER).join(AUTO);
        let others = ["mine.db", "weekly-20270115-080000.db.partial"].map(|name| auto.join(name));
        for other in &others {
            fs::write(other, "").unwrap();
        }
        change(&app, "B");
        assert!(back_up(&app, 40));
        assert_eq!(days(&app, 40), [40, 31, 7]);
        assert!(others.iter().all(|other| other.exists()));

        settings.weekly_backup = false;
        app.core.store.save_settings(&settings).unwrap();
        assert!(!back_up(&app, 80), "switched off");
    }

    #[test]
    fn a_clock_that_was_wrong_does_not_make_one_at_every_start() {
        let temp = tempfile::tempdir().unwrap();
        let app = open(temp.path());
        for (day, name, is_made) in
            [(1000, "A", true), (0, "B", true), (1, "C", false), (-1, "D", false), (8, "E", true)]
        {
            change(&app, name);
            assert_eq!(back_up(&app, day), is_made, "{day}");
        }
        // The one from the future is not what comes first, nor what the next one is compared with.
        assert_eq!(days(&app, 8), [8, 0, 1000]);
        for day in [15, 22, 29] {
            assert!(!back_up(&app, day), "nothing changed");
        }
        assert_eq!(days(&app, 29), [8, 0, 1000]);
    }

    #[test]
    fn a_failed_one_removes_nothing_and_a_full_drive_gets_none() {
        let temp = tempfile::tempdir().unwrap();
        let app = open(temp.path());
        for (day, name) in [(0, "A"), (7, "B"), (14, "C")] {
            change(&app, name);
            assert!(back_up(&app, day));
        }
        change(&app, "D");
        let clock = Timestamp(START + 21 * WEEK / 7);
        assert!(!back_up_if_due(&app.core, clock, |_| Ok(RESERVE)).unwrap());
        // The place is taken by something that cannot be replaced.
        let target = app.core.folder.join(FOLDER).join(AUTO).join(super::super::name_with_time(KIND, clock));
        fs::create_dir_all(target.join("in the way")).unwrap();
        back_up_if_due(&app.core, clock, |_| Ok(ROOM)).unwrap_err();
        fs::remove_dir_all(target).unwrap();
        assert_eq!(days(&app, 21), [14, 7, 0]);
        assert!(back_up(&app, 21), "the next start tries again");
        assert_eq!(days(&app, 21), [21, 14, 7]);
        let left = fs::read_dir(&app.core.folder).unwrap().flatten();
        assert!(!left.into_iter().any(|entry| entry.file_name().to_string_lossy().starts_with(".copy-")));
    }

    #[test]
    fn a_weekly_backup_can_be_restored() {
        let temp = tempfile::tempdir().unwrap();
        let app = open(temp.path());
        change(&app, "A");
        app.back_up_weekly(Duration::from_millis(1));
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let backup = loop {
            if let Some(backup) = runtime.block_on(app.weekly_backups()).unwrap().pop() {
                break backup;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        change(&app, "B");
        assert_eq!(runtime.block_on(app.read_backup(backup.path)).unwrap().libraries, 1);
        runtime.block_on(app.accept_backup()).unwrap();
        drop(app);
        let app = open(temp.path());
        assert_eq!(app.restored(), Some(Restored::Done));
        assert_eq!(app.core.store.libraries().unwrap().len(), 1);
    }
}
