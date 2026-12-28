//! Images from files and the internet; both are untrusted.

mod address;
mod decode;
mod download;
mod error;

pub(crate) use decode::decode;
pub use decode::{ImageKind, MAX_IMAGE_BYTES};
pub use download::{DownloadedImage, ImageDownloader};
pub use error::ImageError;
