//! `SQLite` repositories and migrations.
//!
//! [`Store`] is the only entry point. Every call blocks, so callers run it on worker threads. Saving an item whose id
//! is `NEW` inserts it and returns the assigned id; saving one that was deleted meanwhile fails with
//! [`Error::ItemNotFound`]. Each `save_*` call is one transaction: all items are stored or none.
//! Any call can fail with [`Error::Sqlite`]; only other errors are worth a note.

#![expect(clippy::missing_errors_doc, reason = "the common errors are described once, above")]

pub mod backup;
mod duplicates;
mod episodes;
mod error;
mod files;
mod items;
mod libraries;
mod migrations;
mod movie_sets;
mod movies;
mod music;
mod problems;
mod rename_journal;
mod rows;
mod set_lists;
mod settings;
mod shows;
mod sql;
mod storage;
mod store;
mod user_data;

pub use error::{Error, Result};
pub use files::ShownImage;
pub use music::StoredAlbum;
pub use problems::{Runtime, Suspect};
pub use rename_journal::FileBefore;
pub use storage::StoredFiles;
pub use store::Store;
