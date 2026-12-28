use std::path::PathBuf;

use mm_domain::ids::{ItemRef, LibraryId};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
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
