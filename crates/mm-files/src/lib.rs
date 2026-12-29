//! Safe writes, tags of MP3 files, journalled rename and undo, OS trash, downloads of images and subtitles, thumbnail cache.
//!
//! The only crate that changes media folders. Every path goes through a [`LibraryRoot`], which refuses what lies outside
//! of it. Everything except [`ImageDownloader`] and [`SubtitleDownloader`] blocks: call it on a worker thread.

mod error;
mod images;
mod mp3;
mod os;
mod rename;
mod root;
mod subtitles;
mod thumbnails;
mod trash;
mod write;

pub use error::FileError;
pub use images::{DownloadedImage, ImageDownloader, ImageError, ImageKind, MAX_IMAGE_BYTES};
pub use mp3::{Mp3Tags, Refusal, TagChange, TagField, TagPreview, TagWriteError};
pub use os::{DriveSpace, drive_space, is_network, volume};
pub use rename::{
    ItemOutcome, ItemState, JournalError, PathFailure, RenameObserver, execute_rename, is_same_entry, settle_detours,
    undo_rename,
};
pub use root::LibraryRoot;
pub use subtitles::SubtitleDownloader;
pub use thumbnails::{Lookup, ThumbnailCache, ThumbnailSource, ThumbnailWidth};
pub use write::Existing;
