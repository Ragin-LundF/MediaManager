use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags, TransactionBehavior};

use crate::{Error, Result, backup, migrations};

/// Idle read connections to keep; more are opened when more threads read at once.
const IDLE_READERS: usize = 4;

/// The library database: one writer, and readers that never wait for it.
#[derive(Debug)]
pub struct Store {
    pub(crate) path: PathBuf,
    writer: Mutex<Connection>,
    readers: Mutex<Vec<Connection>>,
    /// Everything goes through the writer, in a transaction that never ends well.
    is_rehearsal: bool,
    is_read_only: bool,
}

impl Store {
    /// Opens the database, creating or migrating it. The folder must exist. An older one is copied before.
    ///
    /// # Errors
    /// [`crate::Error::NewerSchema`] when a newer app wrote the database; it stays untouched then.
    pub fn open(path: &Path) -> Result<Self> {
        let mut writer = Connection::open(path)?;
        writer.pragma_update(None, "foreign_keys", true)?;
        if let Some(version) = migrations::outdated(&writer)? {
            backup::before_update(path, version)?;
        }
        migrations::run(&mut writer)?;
        writer.pragma_update(None, "journal_mode", "wal")?;
        // Every commit reaches the disk. Writes come in batches, so this costs little.
        writer.pragma_update(None, "synchronous", "full")?;
        Ok(Self::new(path.to_owned(), writer, false))
    }

    fn new(path: PathBuf, writer: Connection, is_rehearsal: bool) -> Self {
        Self { path, writer: Mutex::new(writer), readers: Mutex::default(), is_rehearsal, is_read_only: false }
    }

    /// From now on every change fails with [`Error::ReadOnly`]. A [`Self::copy`] can be changed.
    #[must_use]
    pub fn read_only(self) -> Self {
        Self { is_read_only: true, ..self }
    }

    fn check_writable(&self) -> Result<()> {
        if self.is_read_only { Err(Error::ReadOnly) } else { Ok(()) }
    }

    /// Runs `work` on one consistent state of the database.
    pub(crate) fn read<T>(&self, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        if self.is_rehearsal {
            return work(&lock(&self.writer));
        }
        let idle = lock(&self.readers).pop();
        let mut connection = match idle {
            Some(connection) => connection,
            None => Connection::open_with_flags(
                &self.path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?,
        };
        let state = connection.transaction()?;
        let result = work(&state);
        drop(state);
        let mut readers = lock(&self.readers);
        if readers.len() < IDLE_READERS {
            readers.push(connection);
        }
        result
    }

    /// Runs `work` in one transaction; an error rolls everything back.
    pub(crate) fn write<T>(&self, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.check_writable()?;
        let mut writer = lock(&self.writer);
        if self.is_rehearsal {
            let step = writer.savepoint()?;
            let result = work(&step)?;
            step.commit()?;
            return Ok(result);
        }
        commit(&mut writer, work)
    }

    /// The same content in memory, to rehearse on for as long as it takes while others go on writing here.
    pub fn copy(&self) -> Result<Self> {
        let mut copy = Connection::open_in_memory()?;
        self.read(|connection| {
            Ok(Backup::new(connection, &mut copy)?.run_to_completion(i32::MAX, Duration::ZERO, None)?)
        })?;
        copy.pragma_update(None, "foreign_keys", true)?;
        Ok(Self::new(PathBuf::new(), copy, true))
    }

    /// Runs `work` on a store that looks like this one and forgets every change afterwards. Nobody can write to this
    /// one meanwhile, not even `work`; a [`Self::copy`] keeps nobody waiting.
    pub fn rehearse<T>(self: &Arc<Self>, work: impl FnOnce(Arc<Self>) -> T) -> Result<T> {
        self.check_writable()?;
        if self.is_rehearsal {
            lock(&self.writer).execute_batch("BEGIN")?;
            let result = work(Arc::clone(self));
            lock(&self.writer).execute_batch("ROLLBACK")?;
            return Ok(result);
        }
        let _writer = lock(&self.writer);
        let connection = Connection::open(&self.path)?;
        connection.pragma_update(None, "foreign_keys", true)?;
        // Never committed: closing the connection rolls it back.
        connection.execute_batch("BEGIN IMMEDIATE")?;
        Ok(work(Arc::new(Self::new(self.path.clone(), connection, true))))
    }

    /// Like `write`, but also survives a power loss right after it returns. On macOS an ordinary sync leaves the data
    /// in the cache of the drive, and a full one takes several milliseconds.
    pub(crate) fn write_durably<T>(&self, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.check_writable()?;
        if self.is_rehearsal {
            return self.write(work);
        }
        let mut writer = lock(&self.writer);
        writer.pragma_update(None, "fullfsync", true)?;
        let result = commit(&mut writer, work);
        writer.pragma_update(None, "fullfsync", false)?;
        result
    }
}

fn commit<T>(connection: &mut Connection, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let result = work(&transaction)?;
    transaction.commit()?;
    Ok(result)
}

/// A panic elsewhere leaves no half-done state behind: its transaction was rolled back.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
