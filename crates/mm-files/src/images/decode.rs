use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader, Limits};

use super::error::ImageError;

/// The largest image file that is read, from the disk or the internet.
pub const MAX_IMAGE_BYTES: u64 = 30 * 1024 * 1024;
/// Twice an 8K image.
const MAX_PIXELS: u64 = 66_000_000;
/// Real ones have less than a tenth; a JPEG cannot hold more than 16 MB.
const MAX_PROFILE_BYTES: usize = 10 * 1024 * 1024;
const MAX_DECODER_BYTES: u64 = 600 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Jpeg,
    Png,
    WebP,
}

impl ImageKind {
    /// For the name of the file. It can differ from what the URL says.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::WebP => "webp",
        }
    }
}

/// Format, width and height by the content; the pixels are not decoded.
pub fn inspect(content: &[u8]) -> Result<(ImageKind, u32, u32), ImageError> {
    let kind = match image::guess_format(content) {
        Ok(ImageFormat::Jpeg) => ImageKind::Jpeg,
        Ok(ImageFormat::Png) => ImageKind::Png,
        Ok(ImageFormat::WebP) => ImageKind::WebP,
        _ => return Err(ImageError::Unreadable),
    };
    let (width, height) = reader(content)?.into_dimensions().map_err(|_| ImageError::Unreadable)?;
    if width == 0 || height == 0 {
        return Err(ImageError::Unreadable);
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(ImageError::TooLarge);
    }
    Ok((kind, width, height))
}

pub fn decode(content: &[u8]) -> Result<DynamicImage, ImageError> {
    inspect(content)?;
    reader(content)?.decode().map_err(|error| match error {
        image::ImageError::Limits(_) => ImageError::TooLarge,
        _ => ImageError::Unreadable,
    })
}

/// Like [`decode`], and turned the way a camera noted it: a new file does not have that note any more. Also gives the
/// colour profile, if it is for the RGB colours that decoding gives.
pub fn decode_upright(content: &[u8]) -> Result<(DynamicImage, Option<Vec<u8>>), ImageError> {
    let mut image = decode(content)?;
    let notes = reader(content)?.into_decoder().and_then(|mut decoder| {
        // A damaged profile is no reason to have no image.
        Ok((decoder.orientation()?, decoder.icc_profile().unwrap_or_default()))
    });
    let (orientation, profile) = notes.map_err(|_| ImageError::Unreadable)?;
    image.apply_orientation(orientation);
    Ok((image, profile.filter(|profile| profile.get(16..20) == Some(b"RGB ") && profile.len() <= MAX_PROFILE_BYTES)))
}

pub fn read_image(path: &Path) -> Result<Vec<u8>, ImageError> {
    let mut content = Vec::new();
    File::open(path)?.take(MAX_IMAGE_BYTES + 1).read_to_end(&mut content)?;
    if content.len() as u64 > MAX_IMAGE_BYTES { Err(ImageError::TooLarge) } else { Ok(content) }
}

fn reader(content: &[u8]) -> Result<ImageReader<Cursor<&[u8]>>, ImageError> {
    let mut reader = ImageReader::new(Cursor::new(content)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODER_BYTES);
    reader.limits(limits);
    Ok(reader)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_file_with_a_huge_picture_is_refused_before_decoding() {
        // Header of a 30,000 x 30,000 PNG.
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x75\x30\0\0\x75\x30\x08\x02\0\0\0".to_vec();
        let checksum = png_checksum(&png[12..]);
        png.extend(checksum.to_be_bytes());
        png.extend(b"\0\0\0\0IDAT\x35\xaf\x06\x1e");

        assert!(matches!(decode(&png), Err(ImageError::TooLarge)));
    }

    fn png_checksum(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(u32::MAX, |sum, byte| {
            (0..8).fold(sum ^ u32::from(*byte), |sum, _| (sum >> 1) ^ (0xedb8_8320 & (sum & 1).wrapping_neg()))
        })
    }
}
