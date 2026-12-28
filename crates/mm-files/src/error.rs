use std::io;

use mm_domain::jobs::ErrorCode;

use crate::rename::JournalError;

/// Why a change to the disk was refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("not a valid path inside a library folder")]
    InvalidPath,
    #[error("a link leads out of the library folder")]
    OutsideRoot,
    #[error("not found")]
    NotFound,
    /// Its drive is there, but the file is at none of the names a rename gave it.
    #[error("at none of its names")]
    Missing,
    #[error("the target already exists")]
    TargetExists,
    #[error("it is not as it was before")]
    Changed,
    /// A move there would be a copy, which can be cut off halfway.
    #[error("the target is on another volume")]
    OtherVolume,
    /// Something this step counts on did not happen.
    #[error("an earlier step failed")]
    DependsOnFailed,
    /// The journal of an interrupted run and the disk do not tell which file is which.
    #[error("it is unclear whether this was renamed")]
    Unclear,
    #[error("the journal could not be written: {0}")]
    Journal(#[source] JournalError),
    #[error("could not be moved to the trash: {0}")]
    Trash(String),
    /// Neither a trash nor the recycle bin of a NAS: a file can only stay or be deleted for good.
    #[error("the drive has no trash: {0}")]
    NoTrash(String),
    #[error(transparent)]
    Io(io::Error),
}

impl FileError {
    #[must_use]
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidPath | Self::OutsideRoot | Self::OtherVolume => ErrorCode::InvalidPath,
            Self::NotFound => ErrorCode::NotFound,
            Self::Missing => ErrorCode::Missing,
            Self::TargetExists => ErrorCode::TargetExists,
            Self::Changed => ErrorCode::Changed,
            Self::Unclear => ErrorCode::Unclear,
            Self::Trash(_) | Self::NoTrash(_) => ErrorCode::TrashFailed,
            Self::DependsOnFailed | Self::Journal(_) => ErrorCode::Internal,
            Self::Io(error) => io_code(error),
        }
    }
}

pub(crate) fn io_code(error: &io::Error) -> ErrorCode {
    match error.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => ErrorCode::PermissionDenied,
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => ErrorCode::DiskFull,
        io::ErrorKind::InvalidFilename => ErrorCode::InvalidPath,
        io::ErrorKind::NotFound => ErrorCode::NotFound,
        _ => ErrorCode::Internal,
    }
}

impl From<io::Error> for FileError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::NotFound,
            io::ErrorKind::AlreadyExists => Self::TargetExists,
            io::ErrorKind::CrossesDevices => Self::OtherVolume,
            _ => Self::Io(error),
        }
    }
}
