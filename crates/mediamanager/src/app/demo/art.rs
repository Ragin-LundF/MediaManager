//! Paints invented posters as SVG: a scene in five flat colours and the title in one of the bundled fonts.

mod scenes;

use std::fmt::Write as _;

use gpui_kit::{Rgba, rgb};

use crate::svg;

pub use scenes::SCENE_COUNT;

/// Sky, deep, light, spot, title.
pub const PALETTES: [[u32; 5]; 16] = [
    [0xE9_B44C, 0x1C_3144, 0xF7_E3B5, 0xD1_462F, 0x1C_3144],
    [0x14_323F, 0x07_161D, 0xD8_E6DF, 0xF2_803D, 0xF6_EBD7],
    [0xC9_D8D3, 0x2B_3A42, 0xF5_F7F2, 0xD7_263D, 0x22_303A],
    [0x7B_1E2B, 0x2A_0A12, 0xF3_C9A5, 0xF0_A63A, 0xFB_E6CF],
    [0xF0_C7B8, 0x3D_2C4E, 0xFF_F1E6, 0xC8_374B, 0x3D_2C4E],
    [0x2F_5D50, 0x0F_2620, 0xE4_D9B0, 0xE8_A33D, 0xF4_EBCB],
    [0xD9_D3C3, 0x26_221F, 0xFF_FFFF, 0x1F_6F8B, 0x26_221F],
    [0x23_395B, 0x0B_1528, 0xB9_D6F2, 0xF4_D35E, 0xF1_F6FB],
    [0xE4_572E, 0x3A_0F0B, 0xFF_D9A0, 0xFF_F3DC, 0xFF_F3DC],
    [0x8F_B8C9, 0x1D_2F3F, 0xEA_F4F4, 0xE3_B23C, 0x14_2331],
    [0x3B_3A4A, 0x15_141D, 0xC9_C3D8, 0xE8_5D75, 0xF2_EEF8],
    [0xB7_C68B, 0x2C_3A1E, 0xF3_F5DC, 0xC6_512E, 0x26_331A],
    [0xF4_F1E8, 0x11_1417, 0xC6_CCD0, 0xD6_2F2F, 0x11_1417],
    [0x5B_2A4F, 0x1E_0C1C, 0xF6_C6D0, 0xF2_9C50, 0xFC_E7E4],
    [0x0F_6E73, 0x05_2C30, 0xCD_EBE3, 0xFF_CB47, 0xF3_FBF4],
    [0xA8_4B2A, 0x2E_130C, 0xF1_D3A8, 0x6F_B1A0, 0xFB_EBD0],
];

/// How a poster sets its title.
pub struct TitleFont {
    family: &'static str,
    weight: u16,
    uppercase: bool,
    line_height: f64,
}

const fn font(family: &'static str, weight: u16, uppercase: bool, line_height: f64) -> TitleFont {
    TitleFont { family, weight, uppercase, line_height }
}

pub const FONTS: [TitleFont; 8] = [
    font("Mona Sans Condensed", 600, true, 0.94),
    font("Mona Sans", 400, true, 1.15),
    font("Bowlby One", 400, false, 1.),
    font("Federo", 400, false, 1.02),
    font("Mona Sans SemiCondensed", 800, false, 1.),
    font("Londrina Solid", 900, true, 0.9),
    font("Mona Sans", 700, false, 1.),
    font("Federo", 400, true, 1.05),
];

/// The random numbers of the design prototype (mulberry32), so its pictures can be compared with the app.
pub struct Random(u32);

impl Random {
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }

    /// 0 up to, but not including, 1.
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let mut t = (self.0 ^ (self.0 >> 15)).wrapping_mul(1 | self.0);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(0x3d | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "small lists"
    )]
    pub fn below(&mut self, count: usize) -> usize {
        (self.next() * count as f64) as usize
    }

    /// One word of a comma-separated list.
    pub fn word<'a>(&mut self, list: &'a str) -> &'a str {
        let index = self.below(list.split(',').count());
        list.split(',').nth(index).unwrap_or_default()
    }
}

#[derive(Debug, Clone)]
pub struct PosterArt {
    pub seed: u32,
    pub palette: usize,
    pub scene: usize,
    pub font: usize,
    pub title_on_top: bool,
    pub title: String,
    pub director: String,
}

impl PosterArt {
    /// 200 x 300. Measures the title, which takes a few milliseconds.
    pub fn svg(&self) -> String {
        let mut random = Random::new(self.seed.wrapping_mul(7919).wrapping_add(13));
        let palette = PALETTES[self.palette].map(rgb);
        let [sky, deep, light, spot, title_color] = palette;
        let font = &FONTS[self.font];
        let only_type = random.next() > 0.9 && self.title.contains(' ');
        let scene = if only_type { String::new() } else { scenes::paint(self.scene, &mut random, palette) };

        let text = if font.uppercase { self.title.to_uppercase() } else { self.title.clone() };
        let lines = wrap(&text, if only_type { 8 } else { 12 });
        let widest = lines.iter().filter_map(|line| svg::text_width(font.family, font.weight, line)).fold(1., f32::max);
        #[expect(clippy::cast_precision_loss, reason = "a handful of lines")]
        let line_heights = lines.len() as f64 * font.line_height;
        let (largest, room) = if only_type { (78., 236.) } else { (36., 92.) };
        let size = f64::min(largest, 17200. / f64::from(widest)).min(room / line_heights);
        let height = line_heights * size;
        let top = if only_type {
            16.
        } else if self.title_on_top {
            22.
        } else {
            268. - height
        };

        let needs_band = !only_type && !scenes::has_room_for_type(self.scene, self.title_on_top);
        let mut band = String::new();
        if needs_band {
            let (y, height) = if self.title_on_top { (0., top + height + 12.) } else { (top - 14., 314. - top) };
            let _ = write!(band, r#"<rect y="{y:.1}" width="200" height="{height:.1}" fill="{}"/>"#, hex(deep));
        }
        let color = if (needs_band || !self.title_on_top) && !only_type { light } else { title_color };

        let centered = random.next() > 0.55 && !only_type;
        let (x, anchor) = if centered { (100, "middle") } else { (14, "start") };
        let mut type_ = String::new();
        let mut baseline = top + 0.8 * font.line_height * size;
        for line in &lines {
            let _ = write!(
                type_,
                r#"<text x="{x}" y="{baseline:.1}" text-anchor="{anchor}" font-family="{}" font-weight="{}" font-size="{size:.1}" fill="{}">{}</text>"#,
                font.family,
                font.weight,
                hex(color),
                svg::escape(line)
            );
            baseline += font.line_height * size;
        }
        let director = format!(
            r#"<text x="{x}" y="286" text-anchor="{anchor}" font-family="Mona Sans" font-weight="600" font-size="6.4" fill="{}">{}</text>"#,
            hex(if only_type { spot } else { light }),
            svg::escape(&self.director)
        );
        let sun = if only_type {
            let below = 276. - top - height;
            format!(
                r#"<circle cx="{:.1}" cy="{:.1}" r="{:.1}" fill="{}"/>"#,
                40. + random.next() * 130.,
                top + height + below / 2.,
                f64::max(9., (below - 26.) * 0.46),
                hex(spot)
            )
        } else {
            String::new()
        };
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="300"><rect width="200" height="300" fill="{}"/>{scene}{sun}{band}{type_}{director}</svg>"#,
            hex(sky)
        )
    }
}

impl PosterArt {
    /// The scene alone, 16:9.
    pub fn backdrop_svg(&self) -> String {
        self.scene_svg((320, 180), "0 100 200 112.5")
    }

    /// The scene alone, square.
    pub fn cover_svg(&self) -> String {
        self.scene_svg((300, 300), "0 60 200 200")
    }

    fn scene_svg(&self, (width, height): (u32, u32), view: &str) -> String {
        let mut random = Random::new(self.seed.wrapping_mul(7919).wrapping_add(13));
        let palette = PALETTES[self.palette].map(rgb);
        random.next();
        let scene = scenes::paint(self.scene, &mut random, palette);
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="{view}"><rect width="200" height="300" fill="{}"/>{scene}</svg>"#,
            hex(palette[0])
        )
    }
}

fn wrap(title: &str, longest: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in title.split(' ') {
        match lines.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= longest => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

pub fn mix(from: Rgba, to: Rgba, amount: f32) -> Rgba {
    let mix = |from: f32, to: f32| from + (to - from) * amount;
    Rgba { r: mix(from.r, to.r), g: mix(from.g, to.g), b: mix(from.b, to.b), a: 1. }
}

fn hex(color: Rgba) -> String {
    format!("#{:06x}", u32::from(color) >> 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scene_and_font_paints_a_valid_poster() {
        for scene in 0..SCENE_COUNT {
            let art = PosterArt {
                seed: u32::try_from(scene).unwrap(),
                palette: scene % PALETTES.len(),
                scene,
                font: scene % FONTS.len(),
                title_on_top: scene % 2 == 0,
                title: "Marzipan & Machete".into(),
                director: "Käthe Ångström".into(),
            };
            assert!(svg::parse(&art.svg()).is_ok(), "scene {scene}");
        }
    }
}
