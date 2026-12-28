//! Tells whether two pictures show the same, although their size and compression differ.

use gpui_kit::RenderImage;

/// Cells and pixels per cell in each direction.
const CELLS: usize = 8;
const SAMPLES: usize = 8;
/// Largest difference of the mean colour of a cell, of 255. Compression changes a cell by one or two, another title or
/// logo by far more.
const LIMIT: u32 = 8;

type Print = [[u32; 3]; CELLS * CELLS];

pub fn are_alike(one: &RenderImage, other: &RenderImage) -> bool {
    let Some((one, other)) = print(one).zip(print(other)) else { return false };
    one.iter().flatten().zip(other.iter().flatten()).all(|(a, b)| a.abs_diff(*b) <= LIMIT)
}

/// The mean colour of each cell.
fn print(picture: &RenderImage) -> Option<Print> {
    let size = picture.size(0);
    let (width, height) = (usize::try_from(size.width.0).ok()?, usize::try_from(size.height.0).ok()?);
    let pixels = picture.as_bytes(0)?.as_chunks::<4>().0;
    let steps = CELLS * SAMPLES;
    let mut print: Print = [[0; 3]; CELLS * CELLS];
    for row in 0..steps {
        for column in 0..steps {
            let place = (2 * row + 1) * height / (2 * steps) * width + (2 * column + 1) * width / (2 * steps);
            let pixel = pixels.get(place)?;
            let cell = &mut print[row / SAMPLES * CELLS + column / SAMPLES];
            for (sum, value) in cell.iter_mut().zip(pixel) {
                *sum += u32::from(*value);
            }
        }
    }
    let count = u32::try_from(SAMPLES * SAMPLES).ok()?;
    print.iter_mut().flatten().for_each(|sum| *sum /= count);
    Some(print)
}

#[cfg(test)]
mod tests {
    use image::imageops::{FilterType, resize};
    use image::{Frame, Rgba, RgbaImage};

    use super::*;

    #[test]
    fn size_does_not_matter_but_a_title_does() {
        let art = RgbaImage::from_fn(400, 600, |x, y| {
            let wave = u8::try_from((x * y / 97 + x) % 200).unwrap();
            Rgba([wave, u8::try_from(y * 255 / 600).unwrap(), 255 - wave, 255])
        });
        let mut titled = art.clone();
        for (x, y) in (60..340).flat_map(|x| (450..500).map(move |y| (x, y))) {
            titled.put_pixel(x, y, Rgba([255; 4]));
        }
        let small = resize(&art, 120, 180, FilterType::Triangle);
        let picture = |pixels| RenderImage::new(vec![Frame::new(pixels)]);
        let (art, small, titled) = (picture(art), picture(small), picture(titled));
        assert!(are_alike(&art, &small));
        assert!(!are_alike(&titled, &small));
    }
}
