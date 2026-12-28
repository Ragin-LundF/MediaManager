//! Text that runs top to bottom (or bottom to top), as on the back of a book. GPUI cannot turn text, so it is an image.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "sizes of a line of text in pixels"
)]

use gpui_kit::{Hsla, Rgba, SharedString};
use resvg::tiny_skia::Pixmap;

use crate::svg::{self, escape};

/// All that decides how one line looks. Sizes are in device pixels.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TurnedText {
    pub text: SharedString,
    pub family: SharedString,
    pub weight: u16,
    pub font_size: u32,
    /// Longest allowed line; a longer text ends in "…".
    pub length: u32,
    /// `0xRRGGBBAA`
    pub color: u32,
    pub upwards: bool,
}

impl TurnedText {
    /// Width of the image: room for ascenders and descenders.
    pub fn thickness(&self) -> u32 {
        self.font_size * 5 / 4
    }

    /// As long as the text needs, at most [`Self::length`].
    pub fn render(&self) -> Option<Pixmap> {
        let mut text = self.text.to_string();
        let mut width = self.measure(&text)?;
        let limit = self.length as f32;
        while width > limit {
            let count = text.trim_end_matches('…').chars().count();
            let keep = ((count as f32 * limit / width) as usize).min(count.saturating_sub(1));
            if keep == 0 {
                return None;
            }
            text = text.chars().take(keep).collect::<String>().trim_end().to_owned() + "…";
            width = self.measure(&text)?;
        }
        let length = (width.ceil() as u32 + 2).min(self.length);
        let tree = svg::parse(&self.svg(&text, length, self.upwards)).ok()?;
        svg::rasterize(&tree, self.thickness(), length)
    }

    fn measure(&self, text: &str) -> Option<f32> {
        // Downwards, whatever the direction: there the text starts at 0.
        let tree = svg::parse(&self.svg(text, self.length, false)).ok()?;
        let bounds = tree.root().abs_bounding_box();
        tree.root().has_children().then(|| bounds.y() + bounds.height())
    }

    fn svg(&self, text: &str, length: u32, upwards: bool) -> String {
        let (thickness, size) = (self.thickness(), self.font_size as f32);
        // The x-height sits in the middle of the line.
        let baseline = (thickness as f32 - size * 0.70) / 2.;
        let transform = if upwards {
            format!("translate({} {length}) rotate(-90)", thickness as f32 - baseline)
        } else {
            format!("translate({baseline} 0) rotate(90)")
        };
        let [red, green, blue, alpha] = self.color.to_be_bytes();
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{thickness}" height="{length}"><text transform="{transform}" font-family="{}" font-weight="{}" font-size="{size}" fill="rgb({red},{green},{blue})" fill-opacity="{}">{}</text></svg>"#,
            escape(&self.family),
            self.weight,
            f32::from(alpha) / 255.,
            escape(text),
        )
    }
}

pub fn color_key(color: Hsla) -> u32 {
    u32::from(Rgba::from(color))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spine(text: &'static str, length: u32) -> TurnedText {
        TurnedText {
            text: text.into(),
            family: "Mona Sans Condensed".into(),
            weight: 600,
            font_size: 26,
            length,
            color: 0xffff_ffff,
            upwards: false,
        }
    }

    #[test]
    fn a_long_title_is_shortened_to_the_spine() {
        let short = spine("Umbra", 300).render().unwrap();
        assert!(short.height() < 120, "no longer than its text: {}", short.height());
        let long = spine("Balcony of the Velvet Locksmith and <others> & more", 300).render().unwrap();
        assert!((250..=300).contains(&long.height()), "fills the spine: {}", long.height());
        let up = TurnedText { upwards: true, ..spine("Umbra", 300) }.render().unwrap();
        assert_eq!(up.height(), short.height(), "upwards is measured the same way");
        assert!(spine("Umbra", 5).render().is_none(), "no room at all");
    }

    #[test]
    #[ignore = "measures; run by hand"]
    fn speed() {
        drop(spine("warm up", 300).render());
        let start = std::time::Instant::now();
        for _ in 0..200 {
            spine("Dominion of the Hollow Mirror", 300).render().unwrap();
        }
        println!("200 spines: {:?}", start.elapsed());
    }
}
