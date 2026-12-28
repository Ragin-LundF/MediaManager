//! Makes downloaded images smaller and gives them a format that media servers read.

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageEncoder, ImageResult};

use super::decode::{ImageKind, decode_upright};
use super::download::DownloadedImage;
use super::error::ImageError;

const JPEG_QUALITY: u8 = 92;

impl DownloadedImage {
    /// The image with no side longer than `max_side`, and as JPEG if `to_jpeg`; see-through ones become PNG. An image
    /// that fits already keeps its bytes. **Blocks** for as long as decoding and encoding take.
    ///
    /// # Errors
    /// The image is damaged.
    pub fn fitted(self, max_side: Option<u32>, to_jpeg: bool) -> Result<Self, ImageError> {
        let is_too_large = max_side.is_some_and(|side| self.width.max(self.height) > side);
        if !is_too_large && (!to_jpeg || self.kind == ImageKind::Jpeg) {
            return Ok(self);
        }
        let (mut image, profile) = decode_upright(&self.bytes)?;
        if let Some(side) = max_side.filter(|_| is_too_large) {
            image = image.resize(side, side, FilterType::Lanczos3);
        } else if self.kind == ImageKind::Png && is_transparent(&image) {
            return Ok(self);
        }
        let to_png = self.kind == ImageKind::Png && !to_jpeg || is_transparent(&image);
        let (width, height) = (image.width(), image.height());
        let (kind, bytes) = encode(image, to_png, JPEG_QUALITY, profile)?;
        Ok(Self { bytes, kind, width, height })
    }
}

/// `profile`: what the colours mean.
pub fn encode(
    image: DynamicImage,
    to_png: bool,
    jpeg_quality: u8,
    profile: Option<Vec<u8>>,
) -> Result<(ImageKind, Vec<u8>), ImageError> {
    let mut bytes = Vec::new();
    let (kind, result) = if to_png {
        (ImageKind::Png, write(&image, PngEncoder::new(&mut bytes), profile))
    } else {
        let encoder = JpegEncoder::new_with_quality(&mut bytes, jpeg_quality);
        (ImageKind::Jpeg, write(&image.into_rgb8().into(), encoder, profile))
    };
    // Such as a small file that is higher than a JPEG can be.
    result.map_err(|_| ImageError::Unreadable)?;
    Ok((kind, bytes))
}

fn write(image: &DynamicImage, mut encoder: impl ImageEncoder, profile: Option<Vec<u8>>) -> ImageResult<()> {
    if let Some(profile) = profile {
        encoder.set_icc_profile(profile).map_err(image::ImageError::Unsupported)?;
    }
    image.write_with_encoder(encoder)
}

pub fn is_transparent(image: &DynamicImage) -> bool {
    image.color().has_alpha() && image.to_rgba8().pixels().any(|pixel| pixel.0[3] < u8::MAX)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{ImageDecoder as _, ImageFormat, ImageReader, Rgba, RgbaImage};

    use super::*;
    use crate::images::decode::inspect;

    fn image(format: ImageFormat, width: u32, height: u32, alpha: u8) -> DownloadedImage {
        let pixels = DynamicImage::from(RgbaImage::from_pixel(width, height, Rgba([200, 90, 20, alpha])));
        let pixels = if format == ImageFormat::Jpeg { pixels.into_rgb8().into() } else { pixels };
        let mut bytes = Cursor::new(Vec::new());
        pixels.write_to(&mut bytes, format).unwrap();
        let bytes = bytes.into_inner();
        let (kind, width, height) = inspect(&bytes).unwrap();
        DownloadedImage { bytes, kind, width, height }
    }

    #[track_caller]
    fn assert_is(image: &DownloadedImage, expected: (ImageKind, u32, u32)) {
        assert_eq!((image.kind, image.width, image.height), expected);
        assert_eq!(inspect(&image.bytes).unwrap(), expected, "the file is what it says");
    }

    #[test]
    fn what_fits_keeps_its_bytes() {
        let jpeg = image(ImageFormat::Jpeg, 60, 40, 255);
        assert_eq!(jpeg.clone().fitted(Some(60), true).unwrap().bytes, jpeg.bytes);
        let png = image(ImageFormat::Png, 60, 40, 255);
        assert_eq!(png.clone().fitted(None, false).unwrap().bytes, png.bytes);
        let logo = image(ImageFormat::Png, 60, 40, 100);
        assert_eq!(logo.clone().fitted(None, true).unwrap().bytes, logo.bytes);
    }

    #[test]
    fn the_longer_side_counts_and_the_shape_stays() {
        let fitted = |image: DownloadedImage| image.fitted(Some(30), false).unwrap();
        assert_is(&fitted(image(ImageFormat::Jpeg, 60, 40, 255)), (ImageKind::Jpeg, 30, 20));
        assert_is(&fitted(image(ImageFormat::Png, 40, 60, 255)), (ImageKind::Png, 20, 30));
    }

    #[test]
    fn only_see_through_images_do_not_become_jpeg() {
        let converted = |image: DownloadedImage| image.fitted(None, true).unwrap();
        assert_is(&converted(image(ImageFormat::Png, 6, 4, 255)), (ImageKind::Jpeg, 6, 4));
        assert_is(&converted(image(ImageFormat::WebP, 6, 4, 255)), (ImageKind::Jpeg, 6, 4));
        assert_is(&converted(image(ImageFormat::WebP, 6, 4, 100)), (ImageKind::Png, 6, 4));
    }

    #[test]
    fn a_photo_is_not_turned_on_its_side() {
        let photo = image(ImageFormat::Jpeg, 60, 40, 255);
        // An Exif block that says "rotate by 90 degrees", right after the start of the file.
        let exif = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        let bytes = [&photo.bytes[..2], exif, &photo.bytes[2..]].concat();
        let turned = DownloadedImage { bytes, ..photo };
        assert_is(&turned.fitted(Some(30), false).unwrap(), (ImageKind::Jpeg, 20, 30));
    }

    #[test]
    fn colours_keep_their_meaning() {
        let profile = |space: &[u8]| [&[0; 16], space, &[7; 40]].concat();
        let pixels = DynamicImage::from(RgbaImage::from_pixel(60, 40, Rgba([200, 90, 20, 255])));
        for (space, is_kept) in [(b"RGB ", true), (b"CMYK", false)] {
            for (to_jpeg, kind) in [(false, ImageKind::Png), (true, ImageKind::Jpeg)] {
                let (_, bytes) = encode(pixels.clone(), true, 0, Some(profile(space))).unwrap();
                let image = DownloadedImage { bytes, kind: ImageKind::Png, width: 60, height: 40 };
                let fitted = image.fitted(Some(30), to_jpeg).unwrap();
                assert_is(&fitted, (kind, 30, 20));
                let reader = ImageReader::new(Cursor::new(&fitted.bytes)).with_guessed_format().unwrap();
                let kept = reader.into_decoder().unwrap().icc_profile().unwrap();
                assert_eq!(kept, is_kept.then(|| profile(space)));
            }
        }
    }

    #[test]
    fn a_damaged_image_is_an_error() {
        let mut png = image(ImageFormat::Png, 60, 40, 255);
        png.bytes.truncate(60);
        assert!(matches!(png.fitted(None, true), Err(ImageError::Unreadable)));
    }
}
