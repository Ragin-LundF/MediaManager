//! The design tokens as written in `assets/tokens.json`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use gpui_kit::{Hsla, SharedString};
use serde::Deserialize;

pub static TOKENS: LazyLock<Tokens> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/tokens.json")).expect("the bundled tokens are valid")
});

#[derive(Debug, Deserialize)]
pub struct Tokens {
    #[serde(rename = "type")]
    pub type_sizes: TypeSizes,
    pub motion: Motion,
    pub library_colors: BTreeMap<String, Hsla>,
    pub themes: BTreeMap<String, ThemeTokens>,
}

/// Points at the normal text size.
#[derive(Debug, Deserialize)]
pub struct TypeSizes {
    pub micro: f32,
    pub small: f32,
    pub body: f32,
    pub lead: f32,
    pub h3: f32,
    pub h2: f32,
    pub h1: f32,
    pub hero: f32,
}

/// Milliseconds and cubic Bézier points.
#[derive(Debug, Deserialize)]
#[allow(dead_code, reason = "the features of wave 4 use the rest")]
pub struct Motion {
    pub base: u64,
    pub open: u64,
    pub ease_out: [f32; 4],
    pub ease_pull: [f32; 4],
}

#[derive(Debug, Deserialize)]
pub struct ThemeTokens {
    pub font: Font,
    pub radius: Radius,
    pub shelf: ShelfTokens,
    pub label_shape: LabelShape,
    pub light: Palette,
    pub dark: Palette,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Font {
    pub ui: SharedString,
    pub title: SharedString,
    pub title_weight: f32,
    pub title_scale: f32,
    pub title_uppercase: bool,
    pub spine: SharedString,
    pub spine_weight: u16,
    pub body: f32,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Radius {
    pub control: f32,
    pub panel: f32,
    pub case: f32,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct ShelfTokens {
    pub height: f32,
    pub pattern: BoardPattern,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardPattern {
    Dots,
    Stripes3,
    DoubleLine,
    Bars8,
    Cut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelShape {
    Rounded,
    Stepped,
    Cut,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Shadow {
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Hsla,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Shadows {
    pub case: Vec<Shadow>,
    pub pull: Vec<Shadow>,
    pub pop: Vec<Shadow>,
}

/// The colour roles of one theme in one mode; `spec-plan/design/design.md` section 3 explains them.
#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code, reason = "the features of wave 4 use the rest")]
pub struct Palette {
    pub bg: Hsla,
    pub surface: Hsla,
    pub surface_raised: Hsla,
    pub surface_sunken: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub line: Hsla,
    pub line_strong: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub accent_ink: Hsla,
    pub focus: Hsla,
    pub shelf: Hsla,
    pub shelf_lip: Hsla,
    pub rail: Hsla,
    pub on_rail: Hsla,
    pub sleeve: Hsla,
    pub on_sleeve: Hsla,
    pub gap: Hsla,
    pub ok: Hsla,
    pub warn: Hsla,
    pub error: Hsla,
    pub info: Hsla,
    pub hover: Hsla,
    pub press: Hsla,
    pub selected: Hsla,
    pub ok_soft: Hsla,
    pub warn_soft: Hsla,
    pub error_soft: Hsla,
    pub diff_add: Hsla,
    pub diff_cut: Hsla,
    pub scrim: Hsla,
    pub shadow: Shadows,
    /// Only for [`BoardPattern::Stripes3`].
    pub stripe_1: Option<Hsla>,
    pub stripe_2: Option<Hsla>,
    pub stripe_3: Option<Hsla>,
    /// Only for [`BoardPattern::Bars8`].
    #[serde(default)]
    pub shelf_bars: Vec<Hsla>,
}
