//! Long-running work: kinds, progress and errors per item.

use crate::ids::{ItemRef, JobId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobKind {
    Scan,
    Probe,
    /// Looks for videos that end too early.
    Check,
    Scrape,
    /// Finds albums and artists at the music services. It changes only the database.
    MatchMusic,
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
    /// Writes what the library shows into the tags of MP3 files.
    WriteTags,
    /// Puts back the tags that were there before, or finishes a write that was cut off.
    RestoreTags,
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
    /// About how long it still takes, for jobs that wait for a slow service.
    pub seconds_left: Option<u32>,
    /// A service has too much to do; the job goes on by itself.
    pub is_paused: bool,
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
    /// The drive has no Trash, and only some files of a folder could be deleted. The log names them.
    DeletedInPart,
    /// An undone rename had moved these files to the Trash, and only the user can put them back.
    InTrash,
    /// A file of a rename is at none of its names, so nothing can be done with it.
    Missing,
    /// Movies can only become one inside the same folder of a library.
    OtherFolder,
    /// No other whole video of the title is there, so this one stays.
    LastVideo,
    /// Another file is a link that leads to this one, or could.
    LinkedTo,
    /// A DVD or Blu-ray is many files; the app does not take one away from a title that stays.
    IsDisc,
    /// A file or an answer that cannot be read.
    InvalidData,
    /// The end of a video is missing.
    EndsEarly,
    /// Videos of this type do not say how large they should be, so nobody can tell whether their end is missing.
    CannotCheck,
    /// An `artist.nfo` lies in a folder that is a category, not an artist. A media server takes it for an artist.
    NotAnArtist,
    /// An album or artist without a folder that belongs to it alone has no place for its files.
    NoOwnFolder,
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
    /// The settings do not allow the app to write tags into MP3 files.
    TagsNotAllowed,
    /// The app does not touch this MP3 file, because something about it is unclear.
    TagsRefused,
    /// The drive did not keep the new file as it was written, so the old one stayed.
    CopyDiffers,
    /// A drive failed while a file was put in place. The whole new file lies beside it under another name.
    LeftBeside,
    /// A drive failed while tags were written into a file. Its sound is untouched.
    TagsHalfWritten,
    /// A copy of a song that was cut off lies beside the file with its name.
    CopyBeside,
    Internal,
}

impl ErrorCode {
    /// Something the user may want to know, though nothing went wrong.
    #[must_use]
    pub fn is_hint(self) -> bool {
        self == Self::NotAnArtist
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemError {
    /// `None` when there is no item yet, e.g. for a folder that cannot be read.
    pub item: Option<ItemRef>,
    /// Title or path, for display.
    pub label: String,
    pub code: ErrorCode,
}
