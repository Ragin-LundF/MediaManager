//! Long-running work: kinds, progress and errors per item.

use crate::ids::{ItemRef, JobId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobKind {
    Scan,
    Probe,
    Scrape,
    /// Gets new ratings and nothing else.
    Ratings,
    Artwork,
    Trailers,
    Subtitles,
    /// Changes many items at once, e.g. their tags.
    Change,
    Nfo,
    Trash,
    Rename,
    UndoRename,
    /// Compares watched state and ratings with Trakt or Kodi.
    Sync,
    /// Tells media servers about changed files. Only listed when a server does not answer.
    ServerRefresh,
    /// Runs a program of the user.
    Command,
    /// Brings the offline library up to date.
    Offline,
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
    /// The app cannot tell whether an interrupted rename got to this title, so it left the names alone.
    Unclear,
    /// The title has its new names, but an unwanted file could not go to the Trash.
    NotTrashed,
    /// The drive has no Trash that takes a file, so the file stayed and nothing replaced it.
    TrashFailed,
    /// An undone rename had moved these files to the Trash, and only the user can put them back.
    InTrash,
    /// A file of a rename is at none of its names, so nothing can be done with it.
    Missing,
    /// Movies can only become one inside the same folder of a library.
    OtherFolder,
    /// A file or an answer that cannot be read.
    InvalidData,
    /// A program such as `ffprobe` is not installed.
    ToolMissing,
    /// Trailers need `yt-dlp`, which the user installs.
    YtDlpMissing,
    /// `yt-dlp` could not get the video.
    TrailerFailed,
    /// No trailer is known that the app may download.
    NoTrailer,
    /// Nothing fits this video in the wanted languages.
    NoSubtitle,
    /// `ffprobe` has not read the video, so nobody knows which subtitles are in it.
    NotProbed,
    Network,
    RateLimited,
    /// The API key is missing or wrong.
    Unauthorized,
    /// The account at a service cannot hold more.
    AccountLimit,
    /// The account has no downloads left for today.
    QuotaUsed,
    /// No library of a media server has the changed folders.
    UnknownFolders,
    /// The address of a media server came with a portable folder, and the user has not checked it on this computer.
    UnconfirmedServer,
    /// No search result fits well enough.
    NoMatch,
    /// A program of the user reported a failure.
    CommandFailed,
    /// A program took too long and was ended, e.g. because a network drive does not answer.
    TimedOut,
    /// A program would take the name of a title for an option.
    LooksLikeOption,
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
