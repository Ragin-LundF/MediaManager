//! One file with everything the user would miss: library, settings, looks and saved views. API keys are not in it, they
//! are in a file of their own.
//!
//! A backup is restored in two steps. [`App::read_backup`] copies it beside the data and checks the copy; nothing else
//! changes. After [`App::accept_backup`] the next start exchanges the files, before anybody uses them.

mod restore;
mod weekly;

use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use mm_domain::ids::Timestamp;
use mm_domain::jobs::ErrorCode;
use mm_domain::settings::Settings;
use mm_store::Store;
use mm_store::backup::{open_backup, settle};
use tempfile::{NamedTempFile, TempDir};
use time::OffsetDateTime;
use time::format_description::BorrowedFormatItem;
use time::macros::format_description;

use crate::{App, Error, FileChangeKind, Reply, Result, lock};
pub(crate) use restore::restore;
pub use weekly::WeeklyBackup;

/// How libraries are shown, beside the database.
pub const LOOKS_FILE: &str = "looks.json";
pub(crate) const DATABASE: &str = "library.db";
/// A backup that was checked and waits for the answer of the user. Without one it is gone after the next start.
const CHECKED: &str = "restore.new";
/// A backup that takes the place of the data at the next start.
const ACCEPTED: &str = "restore";
/// The last backup that could not take the place of the data.
const REFUSED: &str = "restore.failed";
/// Begins the names of folders for [`place_for_copy`].
const COPY_PREFIX: &str = ".copy-";
/// Far more than any library needs: 5,000 movies are about 50 MB.
const LARGEST: u64 = 2 * 1024 * 1024 * 1024;
/// In the names of backups the app makes by itself, as UTC.
const NAME_TIME: &[BorrowedFormatItem<'_>] = format_description!("[year][month][day]-[hour][minute][second]");

/// What is in a backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupFacts {
    pub libraries: usize,
    pub movies: usize,
    pub shows: usize,
    /// Own commands. They have to be allowed again.
    pub commands: usize,
}

/// What came of a backup that was to be restored at this start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restored {
    /// The data from before is a backup too, in the folder `backups`.
    Done,
    /// Everything is as it was. The backup is in the folder `restore.failed`.
    Failed,
}

impl App {
    /// Writes a backup to the place the user chose, in one step. A file that is there already is replaced: the save
    /// dialog of the system has asked. Everything else goes on meanwhile.
    pub fn back_up(&self, target: PathBuf) -> Reply<()> {
        self.run(move |core| {
            let folder = target.parent().and_then(|folder| folder.canonicalize().ok());
            let folder = folder.ok_or(Error::File(ErrorCode::NotFound))?;
            // The database itself is there.
            if core.folder.canonicalize().is_ok_and(|data| data == folder) {
                return Err(Error::File(ErrorCode::InvalidPath));
            }
            // SQLite does not get along with every drive.
            let copy = place_for_copy(&core.folder)?;
            let copy = copy.path().join(DATABASE);
            core.store.back_up(&copy, Some(&looks_of(&core.folder)))?;
            let kind = FileChangeKind::of_write(&target);
            hand_over(&copy, &folder, &target).map_err(|error| {
                tracing::warn!(%error, "the backup cannot be written");
                Error::File(crate::error::io_code(&error))
            })?;
            core.note_file(&folder, Path::new(target.file_name().unwrap_or_default()), kind);
            Ok(())
        })
    }

    /// Checks a backup and says what is in it. Nothing is restored before [`Self::accept_backup`].
    ///
    /// Fails with [`Error::UnusableBackup`] or [`Error::NewerDatabase`].
    pub fn read_backup(&self, source: PathBuf) -> Reply<BackupFacts> {
        self.run(move |core| check(&core.folder, &source, &core.settings()?))
    }

    /// The backup that was read last takes the place of all data when the app starts the next time.
    pub fn accept_backup(&self) -> Reply<()> {
        self.run(|core| accept(&core.folder))
    }

    #[must_use]
    pub fn restored(&self) -> Option<Restored> {
        self.restored
    }
}

/// For data that cannot be opened: checks a backup, which then takes its place at the next start. The damaged files are
/// kept in the folder `backups`.
///
/// # Errors
/// As [`App::read_backup`], or [`Error::InUse`].
pub fn restore_damaged(data_folder: &Path, source: &Path) -> Result<()> {
    let _lock = lock::take(data_folder)?;
    check(data_folder, source, &Settings::default())?;
    accept(data_folder)
}

fn check(data: &Path, source: &Path, now: &Settings) -> Result<BackupFacts> {
    /// All of them use the same folder.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let checked = data.join(CHECKED);
    remove(&checked);
    read(source, &checked, now).inspect_err(|_| remove(&checked))
}

fn accept(data: &Path) -> Result<()> {
    let accepted = data.join(ACCEPTED);
    remove(&accepted);
    fs::rename(data.join(CHECKED), accepted).map_err(Error::DataFolder)
}

pub(crate) fn looks_of(folder: &Path) -> String {
    fs::read_to_string(folder.join(LOOKS_FILE)).unwrap_or_default()
}

fn name_with_time(kind: &str, time: Timestamp) -> String {
    let time = OffsetDateTime::from_unix_timestamp(time.0).ok().and_then(|time| time.format(NAME_TIME).ok());
    format!("{kind}{}.db", time.unwrap_or_default())
}

/// For a copy of the database that is needed for a moment.
pub(crate) fn place_for_copy(data: &Path) -> Result<TempDir> {
    tempfile::Builder::new().prefix(COPY_PREFIX).tempdir_in(data).map_err(Error::DataFolder)
}

/// Copies that a crash left. To be called while this process alone works with the data.
pub(crate) fn remove_copies(data: &Path) {
    for entry in fs::read_dir(data).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(COPY_PREFIX)
            && entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            remove(&entry.path());
        }
    }
}

fn hand_over(copy: &Path, folder: &Path, target: &Path) -> io::Result<()> {
    let mut file = NamedTempFile::new_in(folder)?;
    io::copy(&mut File::open(copy)?, &mut file)?;
    file.as_file().sync_all()?;
    file.persist(target)?;
    Ok(())
}

/// Copies a database that somebody could have changed into the folder `checked`, and opens the copy.
pub(crate) fn copy_in(source: &Path, checked: &Path) -> Result<(Store, Option<String>)> {
    // Before it is opened: a pipe would never end.
    let is_file = fs::metadata(source).map_err(|error| Error::File(crate::error::io_code(&error)))?.is_file();
    if !is_file {
        return Err(Error::UnusableBackup);
    }
    let database = checked.join(DATABASE);
    let mut content = File::open(source).map_err(|error| Error::File(crate::error::io_code(&error)))?.take(LARGEST);
    io::copy(&mut content, &mut File::create(&database).map_err(Error::DataFolder)?).map_err(Error::DataFolder)?;
    if content.limit() == 0 {
        return Err(Error::UnusableBackup);
    }
    Ok(open_backup(&database)?)
}

fn read(source: &Path, checked: &Path, now: &Settings) -> Result<BackupFacts> {
    fs::create_dir(checked).map_err(Error::DataFolder)?;
    let database = checked.join(DATABASE);
    let (store, looks) = copy_in(source, checked)?;
    // Reading everything a start needs shows that the app can live with it.
    let unusable = |error: mm_store::Error| {
        if error.is_of_drive() {
            return Error::from(error);
        }
        tracing::warn!(%error, "a backup cannot be read");
        Error::UnusableBackup
    };
    let mut settings = store.settings().map_err(unusable)?;
    let facts = BackupFacts {
        libraries: store.libraries().map_err(unusable)?.len(),
        movies: store.movie_rows(None).map_err(unusable)?.len(),
        shows: store.show_rows(None).map_err(unusable)?.len(),
        commands: settings.commands.len(),
    };
    distrust(&mut settings, now);
    store.save_settings(&settings)?;
    // Whatever the database does by itself, it must not change them.
    if store.settings().map_err(unusable)? != settings {
        return Err(Error::UnusableBackup);
    }
    drop(store);
    settle(&database)?;
    if let Some(looks) = looks.filter(|looks| !looks.is_empty()) {
        fs::write(checked.join(LOOKS_FILE), looks).map_err(Error::DataFolder)?;
    }
    File::open(&database).and_then(|file| file.sync_all()).map_err(Error::DataFolder)?;
    Ok(facts)
}

/// A backup from somebody else must not start programs here, nor lead the app to send its servers a key or the paths of
/// this computer, nor choose a folder that is written to, nor allow the app to change audio files. Its commands are not
/// allowed anyway: see `consent`.
fn distrust(settings: &mut Settings, now: &Settings) {
    settings.scan.ffprobe_path.clone_from(&now.scan.ffprobe_path);
    settings.trailers.ytdlp_path.clone_from(&now.trailers.ytdlp_path);
    settings.servers.clone_from(&now.servers);
    settings.offline.clone_from(&now.offline);
    settings.write_mp3_tags = now.write_mp3_tags;
}

fn remove(folder: &Path) {
    if folder.exists()
        && let Err(error) = fs::remove_dir_all(folder)
    {
        tracing::warn!(%error, "a backup that nobody needs stays");
    }
}
