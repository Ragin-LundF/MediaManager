use std::path::PathBuf;

use mm_domain::ids::{ItemRef, LibraryId};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Sqlite(#[source] rusqlite::Error),
    #[error("the database has version {found}, but this app only knows versions up to {supported}")]
    NewerSchema { found: usize, supported: usize },
    #[error("{0:?} is not in the database")]
    ItemNotFound(ItemRef),
    #[error("{0:?} is not in the database")]
    LibraryNotFound(LibraryId),
    /// The folder is a root of `library`, lies inside one, or contains one.
    #[error("{} overlaps with a folder of the library \"{library}\"", path.display())]
    RootOverlaps { path: PathBuf, library: String },
    #[error("the database cannot be copied: {0}")]
    Copy(#[source] std::io::Error),
    /// The database stays as it was, without the update.
    #[error("the database cannot be copied before its update: {0}")]
    BeforeUpdate(#[source] std::io::Error),
    /// Not a database of this app, or a damaged one.
    #[error("the file is no backup of this app, or it is damaged")]
    UnusableBackup,
    #[error("this library can only be read")]
    ReadOnly,
    /// Somebody else still works with the database.
    #[error("the database is in use")]
    InUse,
    #[error("{} is not valid Unicode", .0.display())]
    PathNotUnicode(PathBuf),
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode as Code;

        // Another program holds the file. That passes, so it must not look like a damaged database.
        match error.sqlite_error_code() {
            Some(Code::DatabaseBusy | Code::DatabaseLocked) => Self::InUse,
            _ => Self::Sqlite(error),
        }
    }
}

impl Error {
    /// The drive is full, locked or does not answer. The database may be fine, so nobody should give it up for a backup.
    #[must_use]
    pub fn is_of_drive(&self) -> bool {
        use rusqlite::ErrorCode as Code;

        matches!(
            self,
            Self::Sqlite(rusqlite::Error::SqliteFailure(cause, _)) if matches!(
                cause.code,
                Code::CannotOpen | Code::DiskFull | Code::ReadOnly | Code::SystemIoFailure | Code::PermissionDenied
            )
        )
    }
}
