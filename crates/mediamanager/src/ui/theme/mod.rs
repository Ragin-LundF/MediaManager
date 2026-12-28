//! The app's look. Views take every colour, size, font and duration from [`theme`]; there are no literals elsewhere.

mod tokens;

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::ReduceMotionPreference;
use gpui_kit::base::motion::{Easing, Transition};
use gpui_kit::component::{Theme as ComponentTheme, ThemeMode};
use gpui_kit::{
    Anchor, App, BorrowAppContext as _, BoxShadow, FontWeight, Global, Hsla, Pixels, Rems, SharedString,
    WindowAppearance, black, point, px, rems, white,
};
use mm_domain::settings::{AppearanceSettings, ColorMode};

pub use tokens::{BoardPattern, LabelShape, Palette};

use crate::app::settings_model::SettingsModel;
use tokens::{Shadow, TOKENS};

/// Theme names as stored in the settings, in the order they are offered.
pub const THEMES: [&str; 5] = ["depot", "videothek", "lichtspiel", "testbild", "vorspann"];

/// gpui-component's `text_sm` (0.875 rem) is our body size, so both share one text scale.
const BODY_REMS: f32 = 0.875;

/// Text sizes follow the text size setting through the window's rem size.
#[derive(Debug, Clone, Copy)]
#[allow(dead_code, reason = "the features of wave 4 use the rest")]
pub struct TypeScale {
    pub micro: Rems,
    pub small: Rems,
    pub body: Rems,
    pub lead: Rems,
    pub h3: Rems,
    pub h2: Rems,
    pub h1: Rems,
    pub hero: Rems,
}

pub struct Theme {
    pub name: &'static str,
    pub dark: bool,
    pub colors: Palette,
    pub text: TypeScale,
    pub font_ui: SharedString,
    pub font_title: SharedString,
    pub title_weight: FontWeight,
    pub title_scale: f32,
    pub title_uppercase: bool,
    pub font_spine: SharedString,
    pub spine_weight: u16,
    pub radius_control: Pixels,
    pub radius_panel: Pixels,
    pub radius_case: Pixels,
    pub board: BoardPattern,
    pub board_height: Pixels,
    pub label_shape: LabelShape,
    pub shadow_case: Vec<BoxShadow>,
    pub shadow_pull: Vec<BoxShadow>,
    pub shadow_pop: Vec<BoxShadow>,
}

struct ActiveTheme(Rc<Theme>);

impl Global for ActiveTheme {}

pub fn theme(cx: &App) -> Rc<Theme> {
    Rc::clone(&cx.global::<ActiveTheme>().0)
}

impl Theme {
    /// Views use [`theme`]; only previews of other themes build one.
    pub fn new(name: &str, dark: bool) -> Self {
        let name = THEMES.into_iter().find(|known| *known == name).unwrap_or(THEMES[0]);
        let tokens = &TOKENS.themes[name];
        let colors = if dark { &tokens.dark } else { &tokens.light }.clone();
        let sizes = &TOKENS.type_sizes;
        // Relative to the theme's own body size, which the window's rem size stands for.
        let size = |points: f32| rems(points * BODY_REMS / sizes.body);
        Self {
            name,
            dark,
            text: TypeScale {
                micro: size(sizes.micro),
                small: size(sizes.small),
                body: size(sizes.body),
                lead: size(sizes.lead),
                h3: size(sizes.h3),
                h2: size(sizes.h2),
                h1: size(sizes.h1),
                hero: size(sizes.hero),
            },
            font_ui: tokens.font.ui.clone(),
            font_title: tokens.font.title.clone(),
            title_weight: FontWeight(tokens.font.title_weight),
            title_scale: tokens.font.title_scale,
            title_uppercase: tokens.font.title_uppercase,
            font_spine: tokens.font.spine.clone(),
            spine_weight: tokens.font.spine_weight,
            radius_control: px(tokens.radius.control),
            radius_panel: px(tokens.radius.panel),
            radius_case: px(tokens.radius.case),
            board: tokens.shelf.pattern,
            board_height: px(tokens.shelf.height),
            label_shape: tokens.label_shape,
            shadow_case: shadows(&colors.shadow.case),
            shadow_pull: shadows(&colors.shadow.pull),
            shadow_pop: shadows(&colors.shadow.pop),
            colors,
        }
    }

    /// `text` as this theme writes titles.
    pub fn title_case(&self, text: &str) -> SharedString {
        if self.title_uppercase { text.to_uppercase().into() } else { text.to_owned().into() }
    }

    /// Colour of a library by its stored name.
    #[expect(clippy::unused_self, reason = "all colours come from the theme")]
    pub fn library_color(&self, name: &str) -> Hsla {
        let colors = &TOKENS.library_colors;
        *colors.get(name).unwrap_or(&colors["graphite"])
    }

    pub fn on_library(&self) -> Hsla {
        self.library_color("on")
    }

    /// Print on the white sticker of an unknown file; the same in every theme.
    #[expect(clippy::unused_self, reason = "all colours come from the theme")]
    pub fn sticker_ink(&self) -> Hsla {
        black().blend(white().opacity(0.11))
    }

    /// Light on the edge of a spine.
    #[expect(clippy::unused_self, reason = "all colours come from the theme")]
    pub fn edge_light(&self) -> Hsla {
        white().opacity(0.16)
    }

    /// Shade between two spines, or around paper.
    #[expect(clippy::unused_self, reason = "all colours come from the theme")]
    pub fn edge_dark(&self) -> Hsla {
        black().opacity(0.28)
    }

    /// `color` with a little of `ink` mixed in: the hover state of filled controls.
    pub fn hovered(color: Hsla, ink: Hsla) -> Hsla {
        color.blend(ink.opacity(0.1))
    }

    /// Something is pulled out of a shelf; overshoots a little.
    pub fn pull() -> Transition {
        eased(TOKENS.motion.base, TOKENS.motion.ease_pull)
    }

    /// Something opens or settles.
    #[allow(dead_code, reason = "the features of wave 4 use the rest")]
    pub fn open() -> Transition {
        eased(TOKENS.motion.open, TOKENS.motion.ease_out)
    }

    /// How long [`Self::open`] takes, for movements that run once.
    pub fn open_time() -> Duration {
        Duration::from_millis(TOKENS.motion.open)
    }
}

fn eased(milliseconds: u64, [x1, y1, x2, y2]: [f32; 4]) -> Transition {
    Transition::new(Duration::from_millis(milliseconds)).easing(Easing::CubicBezier { x1, y1, x2, y2 })
}

fn shadows(tokens: &[Shadow]) -> Vec<BoxShadow> {
    tokens
        .iter()
        .map(|shadow| BoxShadow {
            color: shadow.color,
            offset: point(px(0.), px(shadow.y)),
            blur_radius: px(shadow.blur),
            spread_radius: px(shadow.spread),
            inset: false,
        })
        .collect()
}

/// Puts the appearance settings into effect. Call it after they or the look of the system change.
pub fn apply(cx: &mut App) {
    let settings = cx.global::<SettingsModel>().0.appearance.clone();
    let dark = is_dark(settings.color_mode, cx.window_appearance());
    let theme = Rc::new(Theme::new(&settings.theme, dark));
    cx.set_global(ActiveTheme(Rc::clone(&theme)));
    apply_to_components(&theme, &settings, cx);
}

/// `apply` whenever macOS changes between light and dark.
pub fn follow_system(window: &gpui_kit::Window) {
    window.observe_window_appearance(|_, cx| apply(cx)).detach();
}

/// Changes one appearance setting and shows it at once.
pub fn change(cx: &mut App, edit: impl FnOnce(&mut AppearanceSettings)) {
    cx.update_global::<SettingsModel, _>(|settings, _| edit(&mut settings.0.appearance));
    crate::app::settings_model::apply(cx);
    apply(cx);
}

fn is_dark(mode: ColorMode, system: WindowAppearance) -> bool {
    match mode {
        ColorMode::Light => false,
        ColorMode::Dark => true,
        ColorMode::System => matches!(system, WindowAppearance::Dark | WindowAppearance::VibrantDark),
    }
}

/// gpui-component draws its own widgets (inputs, menus, dialogs, tables) with its theme: give it our colours.
fn apply_to_components(theme: &Theme, settings: &AppearanceSettings, cx: &mut App) {
    // `System` follows "Reduce motion" of macOS.
    let motion = if settings.animations { ReduceMotionPreference::System } else { ReduceMotionPreference::Reduce };
    gpui_kit::base::set_reduce_motion_preference(motion, cx);
    let body = TOKENS.themes[theme.name].font.body;
    ComponentTheme::change(if theme.dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    ComponentTheme::update(cx, |component| {
        component.font_family = theme.font_ui.clone();
        component.font_size = px(body / BODY_REMS * f32::from(settings.text_scale) / 100.);
        component.radius = theme.radius_control.min(px(8.));
        component.radius_lg = theme.radius_panel;
        component.notification.placement = Anchor::BottomLeft;
        component.notification.margins.left = px(super::RAIL_WIDTH + 20.);
        component.notification.margins.bottom = px(78.);

        let palette = &theme.colors;
        let to = &mut component.colors;
        to.background = palette.surface;
        to.foreground = palette.text;
        to.border = palette.line;
        to.input = palette.line_strong;
        to.caret = palette.text;
        to.ring = palette.focus;
        to.selection = palette.accent.opacity(0.4);
        to.muted = palette.surface;
        to.muted_foreground = palette.text_muted;
        to.accent = palette.selected;
        to.accent_foreground = palette.text;
        to.popover = palette.surface_raised;
        to.popover_foreground = palette.text;
        to.overlay = palette.scrim;
        to.link = palette.accent_ink;
        to.link_hover = palette.accent_ink;
        to.link_active = palette.accent_ink;
        to.drag_border = palette.accent;
        to.drop_target = palette.accent.opacity(0.2);
        to.progress_bar = palette.accent;
        to.skeleton = palette.sleeve;

        to.primary = palette.accent;
        to.primary_foreground = palette.on_accent;
        to.primary_hover = Theme::hovered(palette.accent, palette.on_accent);
        to.primary_active = to.primary_hover;
        to.button_primary = to.primary;
        to.button_primary_foreground = to.primary_foreground;
        to.button_primary_hover = to.primary_hover;
        to.button_primary_active = to.primary_active;
        to.secondary = palette.surface_raised;
        to.secondary_foreground = palette.text;
        to.secondary_hover = Theme::hovered(palette.surface_raised, palette.text);
        to.secondary_active = to.secondary_hover;
        to.button = to.secondary;
        to.button_foreground = to.secondary_foreground;
        to.button_hover = to.secondary_hover;
        to.button_active = to.secondary_active;
        to.button_secondary = to.secondary;
        to.button_secondary_foreground = to.secondary_foreground;
        to.button_secondary_hover = to.secondary_hover;
        to.button_secondary_active = to.secondary_active;

        to.danger = palette.error;
        to.danger_foreground = palette.surface_sunken;
        to.warning = palette.warn;
        to.warning_foreground = palette.surface_sunken;
        to.success = palette.ok;
        to.success_foreground = palette.surface_sunken;
        to.info = palette.info;
        to.info_foreground = palette.surface_sunken;

        to.list = palette.surface_raised;
        to.list_hover = palette.hover;
        to.list_active = palette.selected;
        to.list_active_border = palette.focus;
        to.table = palette.bg;
        to.table_even = palette.bg;
        to.table_head = palette.surface;
        to.table_head_foreground = palette.text;
        to.table_hover = palette.hover;
        to.table_active = palette.selected;
        to.table_active_border = palette.focus;
        to.table_row_border = palette.line;

        to.slider_bar = palette.text;
        to.slider_thumb = palette.text;
        to.switch = palette.line_strong;
        to.switch_thumb = palette.surface_raised;
        to.tab_bar = palette.surface;
        to.tab_active = palette.text;
        to.tab_active_foreground = palette.surface_raised;
        to.tab_foreground = palette.text;
        to.title_bar = palette.surface;
        to.title_bar_border = palette.line;
        to.scrollbar = gpui_kit::transparent_black();
        to.scrollbar_thumb = palette.line_strong;
        to.scrollbar_thumb_hover = palette.text_muted;
        to.window_border = palette.line;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_loads_with_the_colours_its_board_needs() {
        assert_eq!(THEMES.len(), TOKENS.themes.len());
        for name in THEMES {
            for dark in [false, true] {
                let theme = Theme::new(name, dark);
                assert_eq!(theme.name, name);
                let colors = &theme.colors;
                match theme.board {
                    BoardPattern::Stripes3 => assert!(colors.stripe_1.is_some() && colors.stripe_3.is_some()),
                    BoardPattern::Bars8 => assert_eq!(colors.shelf_bars.len(), 8),
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn an_unknown_theme_falls_back_to_the_first() {
        assert_eq!(Theme::new("default", false).name, "depot");
    }

    #[test]
    fn the_system_decides_only_in_system_mode() {
        assert!(is_dark(ColorMode::System, WindowAppearance::VibrantDark));
        assert!(!is_dark(ColorMode::System, WindowAppearance::Light));
        assert!(is_dark(ColorMode::Dark, WindowAppearance::Light));
        assert!(!is_dark(ColorMode::Light, WindowAppearance::Dark));
    }
}
