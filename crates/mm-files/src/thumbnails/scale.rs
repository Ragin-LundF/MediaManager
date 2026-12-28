use super::index::FileKind;
use crate::images::{ImageError, ImageKind, decode, encode, is_transparent};

const JPEG_QUALITY: u8 = 85;

/// JPEG, or PNG when something is transparent (logos, clear art).
pub fn scale(content: &[u8], width: u32) -> Result<(FileKind, Vec<u8>), ImageError> {
    let image = decode(content)?;
    let small = if image.width() > width { image.thumbnail(width, u32::MAX) } else { image };
    let to_png = is_transparent(&small);
    let (kind, bytes) = encode(small, to_png, JPEG_QUALITY, None)?;
    Ok((if kind == ImageKind::Png { FileKind::Png } else { FileKind::Jpeg }, bytes))
}
