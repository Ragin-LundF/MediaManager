//! Colours of the back of a case, taken from its poster.

use gpui_kit::{Rgba, rgb};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpineColors {
    pub background: Rgba,
    pub band: Rgba,
    /// At least 4.5:1 on `background`.
    pub ink: Rgba,
}

impl SpineColors {
    /// From opaque BGRA pixels: the most common dark or middle colour, and the strongest one that differs from it.
    #[expect(clippy::cast_precision_loss, reason = "shares of small pictures")]
    pub fn of_picture(pixels: &[u8]) -> Self {
        // Sums per colour with 3 bits per channel.
        let mut bins = [[0_u32; 4]; 512];
        for pixel in pixels.as_chunks::<4>().0 {
            let [blue, green, red, _] = pixel.map(u32::from);
            let bin = &mut bins[((red >> 5) << 6 | (green >> 5) << 3 | blue >> 5) as usize];
            for (sum, value) in bin.iter_mut().zip([red, green, blue, 1]) {
                *sum += value;
            }
        }
        let colors: Vec<(Rgba, f32)> = bins
            .iter()
            .filter(|bin| bin[3] > 0)
            .map(|[red, green, blue, count]| {
                let mean = |sum: &u32| *sum as f32 / *count as f32 / 255.;
                (Rgba { r: mean(red), g: mean(green), b: mean(blue), a: 1. }, *count as f32)
            })
            .collect();
        let best = |score: &dyn Fn(Rgba, f32) -> f32| {
            let scored = colors.iter().max_by(|a, b| score(a.0, a.1).total_cmp(&score(b.0, b.1)));
            scored.map_or(rgb(0x0040_4040), |(color, _)| *color)
        };
        let background = best(&|color, count| if luminance(color) > 0.45 { count * 0.1 } else { count });
        let band = best(&|color, count| count.sqrt() * distance(color, background) * (0.1 + saturation(color)));
        Self { background, band, ink: readable(rgb(0x00ff_ffff), background) }
    }
}

/// `ink`, or black or white where it would miss 4.5:1.
pub fn readable(ink: Rgba, background: Rgba) -> Rgba {
    let (a, b) = (luminance(ink), luminance(background));
    if (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5 {
        ink
    } else if b > 0.18 {
        rgb(0x0000_0000)
    } else {
        rgb(0x00ff_ffff)
    }
}

pub fn luminance(color: Rgba) -> f32 {
    let linear = |value: f32| if value <= 0.03928 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

fn saturation(color: Rgba) -> f32 {
    color.r.max(color.g).max(color.b) - color.r.min(color.g).min(color.b)
}

fn distance(a: Rgba, b: Rgba) -> f32 {
    (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spine_takes_the_dark_ground_and_the_strong_accent() {
        const NAVY: [u8; 4] = [90, 40, 20, 255];
        const RED: [u8; 4] = [30, 30, 220, 255];
        const PAPER: [u8; 4] = [235, 240, 240, 255];
        let picture = [[NAVY; 50].as_flattened(), [PAPER; 70].as_flattened(), [RED; 10].as_flattened()].concat();
        let spine = SpineColors::of_picture(&picture);
        assert!(spine.background.b > spine.background.r && luminance(spine.background) < 0.1);
        assert!(spine.band.r > 0.8 && spine.band.g < 0.2);
        assert_eq!(spine.ink, rgb(0x00ff_ffff));
        // Whatever the picture is, the text on it can be read.
        for gray in (0..=255_u8).step_by(5) {
            let spine = SpineColors::of_picture(&[gray, gray, gray, 255]);
            let (a, b) = (luminance(spine.ink), luminance(spine.background));
            assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5, "{gray}");
        }
    }
}
