//! Use cases, job queue, events and composition root.
//!
//! [`App`] is the only entry point for the UI. Its calls return at once with a [`Reply`] to await on any executor; the
//! work runs on threads of the app. Long work is a job that reports through [`AppEvent`]s.
//!
//! A new use case gets a module of its own with an `impl App` block. If it is a job, it calls `JobQueue::start` with a
//! function that gets a `JobContext`. Whoever loads items, changes and saves them holds `Core::change_items` meanwhile.

mod app;
mod artwork;
mod bulk;
mod edit;
mod error;
mod events;
mod images;
mod items;
mod jobs;
mod libraries;
mod marks;
mod nfo;
mod probe;
mod query;
mod rename;
mod retry;
mod scan;
mod scrape;
mod series;
mod services;
mod sets;
mod settings;
mod watch;

pub use app::{App, Reply};
pub use artwork::ImageChoice;
pub use bulk::BulkChange;
pub use edit::Saved;
pub use error::{Error, Result};
pub use events::AppEvent;
pub use jobs::JobStatus;
pub use mm_files::{DownloadedImage, FileError, ImageError, ImageKind, ThumbnailWidth};
/// Names of artwork and NFO files, for the settings page.
pub use mm_naming::names;
/// Rename templates: the known tokens, checks and an example for the settings page.
pub use mm_naming::template;
pub use mm_providers::{
    ProviderError, SearchQuery, TMDB_ATTRIBUTION, TMDB_URL, TVMAZE_ATTRIBUTION, TVMAZE_LICENCE_URL, TVMAZE_URL,
};
pub use query::ShowDetail;
pub use scrape::ScrapeOptions;
pub use services::Services;
pub use settings::{KeychainError, SecretStore};
pub use watch::Patience;
