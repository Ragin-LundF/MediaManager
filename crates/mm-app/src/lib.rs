//! Use cases, job queue, events and composition root.
//!
//! [`App`] is the only entry point for the UI. Its calls return at once with a [`Reply`] to await on any executor; the
//! work runs on threads of the app. Long work is a job that reports through [`AppEvent`]s.
//!
//! A new use case gets a module of its own with an `impl App` block. If it is a job, it calls `JobQueue::start` with a
//! function that gets a `JobContext`. Whoever loads items, changes and saves them holds `Core::change_items` meanwhile.
//! What can change files in media folders does it through `Core` (see `disk`) and takes [`Files`];
//! `preview::with_files` then either does it, or runs the same code without any effect to list the files for a question.

mod app;
mod artwork;
mod backup;
mod bulk;
mod commands;
mod consent;
mod disk;
mod duplicates;
mod edit;
mod error;
mod events;
mod export;
mod images;
mod items;
mod jobs;
mod kinds;
mod libraries;
mod lock;
mod marks;
mod nfo;
mod offline;
mod order;
mod preview;
mod probe;
mod process;
mod query;
mod record;
mod rename;
mod retry;
mod scan;
mod scrape;
mod series;
mod servers;
mod services;
mod sets;
mod settings;
mod subtitles;
mod sync;
mod trailers;
mod versions;
mod watch;

pub use app::{App, Reply};
pub use artwork::ImageChoice;
pub use backup::{BackupFacts, LOOKS_FILE, Restored, restore_damaged};
pub use bulk::{BulkChange, WordList};
pub use commands::{CommandProblem, check as check_command};
pub use consent::{confirm as confirm_folder, is_confirmed as is_folder_confirmed};
pub use edit::Saved;
pub use error::{Error, Result};
pub use events::AppEvent;
pub use export::ListedTitle;
pub use jobs::{JobStatus, ScanFolder};
pub use kinds::KindChange;
pub use mm_files::{DownloadedImage, FileError, ImageError, ImageKind, ThumbnailWidth};
/// Names of artwork and NFO files, for the settings page.
pub use mm_naming::names;
/// Rename templates: the known tokens, checks and an example for the settings page.
pub use mm_naming::template;
/// What a file name says, to guess what a new folder holds.
pub use mm_parser::{classify, names_an_episode};
pub use mm_providers::{
    DeviceCode, FANART_TV_ATTRIBUTION, FANART_TV_URL, OMDB_ATTRIBUTION, OMDB_URL, OPENSUBTITLES_ATTRIBUTION,
    OPENSUBTITLES_KEY_URL, OPENSUBTITLES_URL, OpenSubtitles, ProviderError, SearchQuery, SubtitleHit, SubtitleQuota,
    TMDB_ATTRIBUTION, TMDB_URL, TRAKT_APPS_URL, TVDB_ATTRIBUTION, TVDB_URL, TVMAZE_ATTRIBUTION, TVMAZE_LICENCE_URL,
    TVMAZE_URL, server_address,
};
pub use offline::{OfflineFolder, OfflineState, has_library as has_offline_library};
pub use order::{EpisodeChanges, FileEpisodes, NumberedTitle, OrderChoice};
pub use preview::{FileChange, FileChangeKind, Files, ItemWork, WritePreview};
pub use query::ShowDetail;
pub use record::{ChangedFile, ChangedFiles, EndedJob, Record, Recorded};
pub use retry::Retry;
pub use scrape::ScrapeOptions;
pub use servers::ServerCheck;
pub use services::Services;
pub use settings::{KeychainError, Secret, SecretStore};
pub use sync::{LoginState, SyncCounts, SyncPlan};
pub use watch::Patience;
