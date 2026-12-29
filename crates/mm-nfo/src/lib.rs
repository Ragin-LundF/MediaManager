//! Reads and writes NFO files for Kodi, Jellyfin, Emby and Plex. Works on bytes and strings, no I/O.
//!
//! Every kind of NFO has a module with a plain data type, `read` and `write`. Reading is tolerant. `write` takes the
//! file it replaces, so that everything in it this crate does not know survives; the same input gives the same bytes.

mod document;
mod error;
mod fields;
mod links;
mod options;
mod text;
mod xml;

pub mod movies;
pub mod music;
pub mod sets;
pub mod tv;

pub use error::NfoError;
pub use fields::artwork::ArtworkUrl;
pub use options::{OffsetAt, ReadNfo, WriteOptions};
pub use xml::write::is_unchanged;
