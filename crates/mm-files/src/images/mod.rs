//! Images from files and the internet; both are untrusted.

mod address;
mod decode;
mod download;
mod error;

pub use decode::{ImageKind, MAX_IMAGE_BYTES};
pub(crate) use decode::{decode, read_image};
pub use download::{DownloadedImage, ImageDownloader};
pub use error::ImageError;
