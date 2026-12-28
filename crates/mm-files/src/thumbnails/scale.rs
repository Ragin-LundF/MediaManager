use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageFormat};

use super::index::FileKind;
use crate::images::{ImageError, decode};

const JPEG_QUALITY: u8 = 85;

/// JPEG, or PNG when something is transparent (logos, clear art).
pub fn scale(content: &[u8], width: u32) -> Result<(FileKind, Vec<u8>), ImageError> {
    let image = decode(content)?;
    let small = if image.width() > width { image.thumbnail(width, u32::MAX) } else { image };
    let mut bytes = Cursor::new(Vec::new());
    let (kind, result) = if is_transparent(&small) {
        (FileKind::Png, small.write_to(&mut bytes, ImageFormat::Png))
    } else {
        let encoder = JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY);
        (FileKind::Jpeg, small.into_rgb8().write_with_encoder(encoder))
    };
    // Such as a small file that is higher than a JPEG can be.
    result.map_err(|_| ImageError::Unreadable)?;
    Ok((kind, bytes.into_inner()))
}

fn is_transparent(image: &DynamicImage) -> bool {
    image.color().has_alpha() && image.to_rgba8().pixels().any(|pixel| pixel.0[3] < u8::MAX)
}
