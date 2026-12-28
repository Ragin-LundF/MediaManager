//! Images from files and the internet; both are untrusted.

mod address;
mod convert;
mod decode;
mod download;
mod error;

pub(crate) use convert::{encode, is_transparent};
pub use decode::{ImageKind, MAX_IMAGE_BYTES};
pub(crate) use decode::{decode, read_image};
pub(crate) use download::Guard;
pub use download::{DownloadedImage, ImageDownloader};
pub use error::ImageError;
