//! Long work in the background: one queue for all kinds of jobs.

mod conflict;
mod connection;
mod context;
mod queue;

use mm_domain::ids::LibraryId;
use mm_domain::jobs::{ErrorCode, ItemError, JobProgress};

use mm_providers::ProviderError;

use crate::Error;

pub(crate) use connection::Connection;
pub(crate) use context::JobContext;
pub(crate) use queue::JobQueue;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobStatus {
    pub progress: JobProgress,
    /// `None` for work on several libraries.
    pub library: Option<LibraryId>,
    /// Nobody asked for it, so its problems are not worth a message.
    pub is_quiet: bool,
}

/// Why a job ends before its work is done.
#[derive(Debug)]
pub(crate) enum Stop {
    Cancelled,
    Failed(ItemError),
}

impl Stop {
    pub fn failed(label: impl Into<String>, code: ErrorCode) -> Self {
        Self::Failed(ItemError { item: None, label: label.into(), code })
    }

    pub fn from_error(label: &str, error: &Error) -> Self {
        let code = match error {
            Error::Provider(error) => error.code(),
            Error::Keychain => ErrorCode::PermissionDenied,
            Error::File(code) => *code,
            Error::DataFolder(error) => crate::error::io_code(error),
            Error::RootOverlaps { .. } => ErrorCode::InvalidPath,
            Error::UnconfirmedServer => ErrorCode::UnconfirmedServer,
            _ => ErrorCode::Internal,
        };
        Self::failed(label, code)
    }
}

impl From<ProviderError> for Stop {
    fn from(error: ProviderError) -> Self {
        Self::failed("", error.code())
    }
}

impl From<mm_store::Error> for Stop {
    fn from(error: mm_store::Error) -> Self {
        tracing::error!(%error, "a job cannot use the database");
        Self::failed("", ErrorCode::Internal)
    }
}
