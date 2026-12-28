//! Use cases, job queue, events and composition root.
//!
//! [`App`] is the only entry point for the UI. Its calls return at once with a [`Reply`] to await on any executor; the
//! work runs on threads of the app. Long work is a job that reports through [`AppEvent`]s.
//!
//! A new use case gets a module of its own with an `impl App` block. If it is a job, it calls `JobQueue::start` with a
//! function that gets a `JobContext`. Whoever loads items, changes and saves them holds `Core::change_items` meanwhile.

mod app;
mod error;
mod events;
mod images;
mod jobs;
mod libraries;
mod probe;
mod query;
mod scan;
mod settings;

pub use app::{App, Reply};
pub use error::{Error, Result};
pub use events::AppEvent;
pub use jobs::JobStatus;
pub use mm_files::ThumbnailWidth;
pub use query::ShowDetail;
pub use settings::{KeychainError, SecretStore};
