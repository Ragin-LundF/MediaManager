//! Long-running work: kinds, progress and errors per item.

use crate::ids::{ItemRef, JobId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobKind {
    Scan,
    Probe,
    Scrape,
    Artwork,
    /// Changes many items at once, e.g. their tags.
    Change,
    Nfo,
    Trash,
    Rename,
    UndoRename,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobState {
    Queued,
    Running,
    /// Finished, possibly with item errors.
    Done,
    Cancelled,
    /// Could not run at all.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobProgress {
    pub id: JobId,
    pub kind: JobKind,
    pub state: JobState,
    pub done: u32,
    /// `None` while the amount of work is unknown.
    pub total: Option<u32>,
    /// Title or file name of the item in work.
    pub current: Option<String>,
    pub error_count: u32,
}

/// Error codes; the UI has a text for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    NotFound,
    PermissionDenied,
    DiskFull,
    TargetExists,
    InvalidPath,
    /// Not what it was when the user looked at it.
    Changed,
    /// The user changed the item while its new data was on the way; the item stays as the user left it.
    ChangedMeanwhile,
    /// Files the library does not know, or those of other items, stayed where they are.
    OthersLeft,
    /// A file or an answer that cannot be read.
    InvalidData,
    /// A program such as `ffprobe` is not installed.
    ToolMissing,
    Network,
    RateLimited,
    /// The API key is missing or wrong.
    Unauthorized,
    /// No search result fits well enough.
    NoMatch,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemError {
    /// `None` when there is no item yet, e.g. for a folder that cannot be read.
    pub item: Option<ItemRef>,
    /// Title or path, for display.
    pub label: String,
    pub code: ErrorCode,
}
