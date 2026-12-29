use std::io;

use mm_domain::jobs::ErrorCode;

#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("ffprobe not found")]
    NotFound,
    #[error("ffprobe cannot be started: {0}")]
    Start(#[source] io::Error),
    #[error("the file cannot be read: {0}")]
    Io(#[from] io::Error),
    #[error("the disc folder has no title to probe")]
    NoDiscTitle,
    #[error("ffprobe took too long")]
    Timeout,
    #[error("cancelled")]
    Cancelled,
    #[error("ffprobe cannot read the file ({0})")]
    Failed(std::process::ExitStatus),
    /// Only this one is about the file itself. A drive that went away ends in [`Self::Failed`].
    #[error("ffprobe finds no video in the file")]
    Damaged,
    #[error("the answer of ffprobe is too large")]
    TooLarge,
    #[error("the answer of ffprobe is not readable")]
    InvalidOutput,
}

impl ProbeError {
    /// The code the UI shows. [`Self::Cancelled`] is not a failure; handle it before reporting.
    #[must_use]
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::NotFound | Self::Start(_) => ErrorCode::ToolMissing,
            Self::Io(error) => match error.kind() {
                io::ErrorKind::NotFound => ErrorCode::NotFound,
                io::ErrorKind::PermissionDenied => ErrorCode::PermissionDenied,
                _ => ErrorCode::InvalidData,
            },
            Self::NoDiscTitle | Self::Failed(_) | Self::Damaged | Self::TooLarge | Self::InvalidOutput => {
                ErrorCode::InvalidData
            }
            Self::Timeout => ErrorCode::TimedOut,
            Self::Cancelled => ErrorCode::Internal,
        }
    }
}
