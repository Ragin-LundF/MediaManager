//! Safe writes, journalled rename and undo, OS trash, downloads of images and subtitles, thumbnail cache.
//!
//! The only crate that changes media folders. Every path goes through a [`LibraryRoot`], which refuses what lies outside
//! of it. Everything except [`ImageDownloader`] and [`SubtitleDownloader`] blocks: call it on a worker thread.

mod error;
mod images;
mod os;
mod rename;
mod root;
mod subtitles;
mod thumbnails;
mod trash;
mod write;

pub use error::FileError;
pub use images::{DownloadedImage, ImageDownloader, ImageError, ImageKind, MAX_IMAGE_BYTES};
pub use os::is_network;
pub use rename::{
    ItemOutcome, ItemState, JournalError, PathFailure, RenameObserver, execute_rename, is_same_entry, settle_detours,
    undo_rename,
};
pub use root::LibraryRoot;
pub use subtitles::SubtitleDownloader;
pub use thumbnails::{Lookup, ThumbnailCache, ThumbnailSource, ThumbnailWidth};
pub use write::Existing;
