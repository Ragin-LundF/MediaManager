//! Safe writes, journalled rename and undo, OS trash, image downloads, thumbnail cache.
//!
//! The only crate that changes media folders. Every path goes through a [`LibraryRoot`], which refuses what lies outside
//! of it. Everything except [`ImageDownloader`] blocks: call it on a worker thread.

mod error;
mod images;
mod os;
mod rename;
mod root;
mod thumbnails;
mod trash;
mod write;

pub use error::FileError;
pub use images::{DownloadedImage, ImageDownloader, ImageError, ImageKind, MAX_IMAGE_BYTES};
pub use rename::{ItemOutcome, ItemState, JournalError, PathFailure, RenameObserver, execute_rename, undo_rename};
pub use root::LibraryRoot;
pub use thumbnails::{Lookup, ThumbnailCache, ThumbnailSource, ThumbnailWidth};
pub use write::Existing;
