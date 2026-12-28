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
    #[error("{} is not valid Unicode", .0.display())]
    PathNotUnicode(PathBuf),
}
