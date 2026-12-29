use std::path::PathBuf;

use mm_domain::jobs::ErrorCode;
use mm_domain::tv::EpisodeNumber;
use mm_files::{FileError, ImageError};
use mm_naming::template::TemplateError;
use mm_providers::ProviderError;

use crate::NumberedTitle;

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
    /// The copy before an update of the database. Nothing was changed.
    #[error("the library cannot be copied before its update: {0}")]
    BeforeUpdate(#[source] std::io::Error),
    #[error("the keychain of the system refused the request")]
    Keychain,
    #[error("database error: {0}")]
    Database(#[source] mm_store::Error),
    /// A provider gave no answer.
    #[error(transparent)]
    Provider(#[from] ProviderError),
    /// An image or a file cannot be used, or the disk refused it.
    #[error("the file cannot be used ({0:?})")]
    File(ErrorCode),
    /// A rename template has a mistake.
    #[error(transparent)]
    Template(#[from] TemplateError),
    #[error("a title is needed")]
    NoTitle,
    /// The tags of its tracks say who an artist is; only the spelling of the name can change.
    #[error("the tags name another artist")]
    OtherArtist,
    /// The user locked the item as a whole.
    #[error("the item is locked")]
    Locked,
    /// The change would touch an episode that the user locked as a whole.
    #[error("the episode \"{}\" is locked", .0.title)]
    EpisodeLocked(NumberedTitle),
    /// Another file of the show is this episode already.
    #[error("another file has the number S{:02}E{:02}", .0.season, .0.episode)]
    NumberTaken(EpisodeNumber),
    /// It has no id of a provider yet, so nobody knows which title it is.
    #[error("the item has no match yet")]
    NoMatch,
    /// No media server of the profile reads such an image.
    #[error("no media server uses this kind of image")]
    UnusedArtwork,
    /// Another sync changed what was compared, or is still at it.
    #[error("another sync came first")]
    OtherSync,
    /// Jellyfin and Emby know who watched what, so the user has to choose one of theirs.
    #[error("no user of the media server is chosen, or it is gone")]
    NoServerUser,
    /// The user did not want to wait.
    #[error("stopped")]
    Stopped,
    /// An item or a file is not as the shown [`crate::WritePreview`] saw it. Nothing was changed.
    #[error("the files are not as the preview saw them")]
    FilesChanged,
    /// Another window or a command line works with the same data.
    #[error("the data of the app is in use")]
    InUse,
    /// A folder for data next to the app that somebody else has made.
    #[error("the folder for the data of the app belongs to somebody else")]
    ForeignFolder,
    /// The address came with a portable folder, and the user has not checked it on this computer.
    #[error("the address of the server is not confirmed")]
    UnconfirmedServer,
    /// Not a backup of this app, or a damaged one.
    #[error("the file is no backup of this app, or it is damaged")]
    UnusableBackup,
    /// This is an offline library.
    #[error("this library can only be read")]
    ReadOnly,
    #[error("there is no offline library in the folder")]
    NoOfflineLibrary,
    #[error("the offline library is damaged")]
    DamagedOfflineLibrary,
    /// An offline library gets a folder of its own.
    #[error("the folder is not empty")]
    FolderNotEmpty,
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
            E::BeforeUpdate(cause) => Self::BeforeUpdate(cause),
            E::Copy(cause) => Self::DataFolder(cause),
            E::UnusableBackup => Self::UnusableBackup,
            E::InUse => Self::InUse,
            E::ReadOnly => Self::ReadOnly,
            E::Sqlite(_) if error.is_of_drive() => Self::DataFolder(std::io::Error::other(error)),
            E::Sqlite(_) => Self::Database(error),
        }
    }
}

impl From<FileError> for Error {
    fn from(error: FileError) -> Self {
        tracing::warn!(%error, "a file cannot be used");
        Self::File(error.code())
    }
}

impl From<ImageError> for Error {
    fn from(error: ImageError) -> Self {
        tracing::warn!(%error, "an image cannot be used");
        Self::File(error.code())
    }
}

pub(crate) fn io_code(error: &std::io::Error) -> ErrorCode {
    match error.kind() {
        std::io::ErrorKind::NotFound => ErrorCode::NotFound,
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => ErrorCode::PermissionDenied,
        std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => ErrorCode::DiskFull,
        std::io::ErrorKind::NotADirectory => ErrorCode::InvalidPath,
        _ => ErrorCode::Internal,
    }
}
