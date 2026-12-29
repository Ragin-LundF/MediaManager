//! Long work in the background: one queue for all kinds of jobs.

mod conflict;
mod connection;
mod context;
mod queue;

use std::path::PathBuf;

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
    /// What a scan is limited to; empty for a whole library and for all other jobs.
    pub folders: Vec<ScanFolder>,
    /// A scan stored something that the library did not know.
    pub has_news: bool,
    /// Somebody pointed to a folder and wants to know that it was looked at.
    pub wants_answer: bool,
}

/// A folder to scan again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanFolder {
    /// With the path of the library folder it lies in.
    pub path: PathBuf,
    /// For titles that lie right in a library folder: only the files there, and nothing below.
    pub is_loose: bool,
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
