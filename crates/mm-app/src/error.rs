use std::path::PathBuf;

use mm_domain::jobs::ErrorCode;

pub type Result<T> = std::result::Result<T, Error>;

/// Why a call failed. No variant holds an API key.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("a library needs a folder")]
    NoRoots,
    /// Not a folder, or it cannot be read now.
    #[error("{} cannot be used as a folder ({code:?})", path.display())]
    RootUnreachable { path: PathBuf, code: ErrorCode },
    /// The folder is a root of `library`, lies inside one, or contains one.
    #[error("{} overlaps with a folder of the library \"{library}\"", path.display())]
    RootOverlaps { path: PathBuf, library: String },
    /// The item or library was removed meanwhile.
    #[error("not in the library any more")]
    NotFound,
    /// Written by a newer version of the app; it stays untouched.
    #[error("the database belongs to a newer version of the app")]
    NewerDatabase,
    #[error("the folder for the data of the app cannot be used: {0}")]
    DataFolder(#[source] std::io::Error),
    #[error("the keychain of the system refused the request")]
    Keychain,
    #[error("database error: {0}")]
    Database(#[source] mm_store::Error),
    /// A bug, or the app is closing.
    #[error("internal error")]
    Internal,
}

impl From<mm_store::Error> for Error {
    fn from(error: mm_store::Error) -> Self {
        use mm_store::Error as E;
        match error {
            E::RootOverlaps { path, library } => Self::RootOverlaps { path, library },
            E::PathNotUnicode(path) => Self::RootUnreachable { path, code: ErrorCode::InvalidPath },
            E::ItemNotFound(_) | E::LibraryNotFound(_) => Self::NotFound,
            E::NewerSchema { .. } => Self::NewerDatabase,
            E::Sqlite(_) => Self::Database(error),
        }
    }
}

pub(crate) fn io_code(error: &std::io::Error) -> ErrorCode {
    match error.kind() {
        std::io::ErrorKind::NotFound => ErrorCode::NotFound,
        std::io::ErrorKind::PermissionDenied => ErrorCode::PermissionDenied,
        std::io::ErrorKind::NotADirectory => ErrorCode::InvalidPath,
        _ => ErrorCode::Internal,
    }
}
