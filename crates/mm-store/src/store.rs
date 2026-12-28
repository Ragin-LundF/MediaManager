use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};

use crate::{Result, migrations};

/// Idle read connections to keep; more are opened when more threads read at once.
const IDLE_READERS: usize = 4;

/// The library database: one writer, and readers that never wait for it.
#[derive(Debug)]
pub struct Store {
    path: PathBuf,
    writer: Mutex<Connection>,
    readers: Mutex<Vec<Connection>>,
}

impl Store {
    /// Opens the database, creating or migrating it. The folder must exist.
    ///
    /// # Errors
    /// [`crate::Error::NewerSchema`] when a newer app wrote the database; it stays untouched then.
    pub fn open(path: &Path) -> Result<Self> {
        let mut writer = Connection::open(path)?;
        writer.pragma_update(None, "foreign_keys", true)?;
        migrations::run(&mut writer)?;
        writer.pragma_update(None, "journal_mode", "wal")?;
        // Every commit reaches the disk. Writes come in batches, so this costs little.
        writer.pragma_update(None, "synchronous", "full")?;
        Ok(Self { path: path.to_owned(), writer: Mutex::new(writer), readers: Mutex::default() })
    }

    /// Runs `work` on one consistent state of the database.
    pub(crate) fn read<T>(&self, work: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let idle = lock(&self.readers).pop();
        let mut connection = match idle {
            Some(connection) => connection,
            None => Connection::open_with_flags(
                &self.path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?,
        };
        let result = work(&connection.transaction()?);
        let mut readers = lock(&self.readers);
        if readers.len() < IDLE_READERS {
            readers.push(connection);
        }
        result
    }

    /// Runs `work` in one transaction; an error rolls everything back.
    pub(crate) fn write<T>(&self, work: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        commit(&mut lock(&self.writer), work)
    }

    /// Like `write`, but also survives a power loss right after it returns. On macOS an ordinary sync leaves the data
    /// in the cache of the drive, and a full one takes several milliseconds.
    pub(crate) fn write_durably<T>(&self, work: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut writer = lock(&self.writer);
        writer.pragma_update(None, "fullfsync", true)?;
        let result = commit(&mut writer, work);
        writer.pragma_update(None, "fullfsync", false)?;
        result
    }
}

fn commit<T>(connection: &mut Connection, work: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let result = work(&transaction)?;
    transaction.commit()?;
    Ok(result)
}

/// A panic elsewhere leaves no half-done state behind: its transaction was rolled back.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
