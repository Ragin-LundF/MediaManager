//! Colours and icons a library can have.

use gpui_kit::base::{Radio, RadioGroup};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Axis, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    div, px,
};
use mm_domain::ids::LibraryId;
use mm_domain::library::Library;

use crate::app::i18n::t;
use crate::ui::settings::edits::change_library;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{focus_ring, icon};

/// Name in the settings and text key, in the order they are given to new libraries.
pub const COLORS: [(&str, &str); 8] = [
    ("red", "color.red"),
    ("teal", "color.teal"),
    ("orange", "color.orange"),
    ("blue", "color.blue"),
    ("green", "color.green"),
    ("violet", "color.violet"),
    ("pink", "color.pink"),
    ("graphite", "color.graphite"),
];

pub const ICONS: [&str; 17] = [
    "film",
    "tv",
    "clapperboard",
    "baby",
    "globe",
    "heart",
    "star",
    "ghost",
    "rocket",
    "swords",
    "drama",
    "popcorn",
    "music",
    "disc-3",
    "trophy",
    "cat",
    "house",
];

pub fn color_choice(library: &Library, cx: &App) -> impl IntoElement + use<> {
    let id = library.id;
    let swatches = COLORS.into_iter().enumerate().map(|(index, (name, text))| {
        let theme = theme(cx);
        let chosen = library.color == name;
        Radio::new(name)
            .checked(chosen)
            .set_position(index + 1, COLORS.len())
            .accessibility_label(t(text))
            .on_change(move |_, _, _, cx| change_library(id, move |library| name.clone_into(&mut library.color), cx))
            .debug_selector(move || format!("color {name}"))
            .flex()
            .items_center()
            .justify_center()
            .size(px(32.))
            .rounded(theme.radius_control)
            .bg(theme.library_color(name))
            .text_color(theme.on_library())
            .focus_visible(|style| style.shadow(focus_ring(&theme)))
            .when(chosen, |swatch| swatch.child(icon("check", px(16.))))
    });
    let swatches: Vec<_> = swatches.collect();
    RadioGroup::new("colors")
        .axis(Axis::Horizontal)
        .aria_label(t("settings.color"))
        .flex()
        .gap(px(6.))
        .children(swatches)
}

pub fn icon_choice(library: &Library, cx: &App) -> impl IntoElement + use<> {
    let id: LibraryId = library.id;
    let icons = ICONS.into_iter().enumerate().map(|(index, name)| {
        let theme = theme(cx);
        let colors = &theme.colors;
        let chosen = library.icon == name;
        let hover = colors.hover;
        Radio::new(name)
            .checked(chosen)
            .set_position(index + 1, ICONS.len())
            .accessibility_label(name)
            .on_change(move |_, _, _, cx| change_library(id, move |library| name.clone_into(&mut library.icon), cx))
            .flex()
            .items_center()
            .justify_center()
            .size(px(32.))
            .rounded(theme.radius_control)
            .map(|radio| {
                if chosen {
                    radio.bg(colors.text).text_color(colors.surface_raised)
                } else {
                    radio.hover(move |style| style.bg(hover))
                }
            })
            .focus_visible(|style| style.shadow(focus_ring(&theme)))
            .child(icon(name, px(16.)))
    });
    let icons: Vec<_> = icons.collect();
    div().w(px(8. * 34.)).child(
        RadioGroup::new("icons")
            .axis(Axis::Horizontal)
            .aria_label(t("settings.icon"))
            .flex()
            .flex_wrap()
            .gap(px(2.))
            .children(icons),
    )
}

#[cfg(test)]
mod tests {
    use gpui_kit::AssetSource as _;

    use super::*;

    #[test]
    fn every_offered_icon_exists() {
        for name in ICONS {
            assert!(matches!(crate::assets::Assets.load(&format!("icons/{name}.svg")), Ok(Some(_))), "{name}");
        }
    }
}
