//! Appearance: every change shows at once in all windows.

use gpui_kit::{App, Context, IntoElement, ParentElement as _, Render, Window, div};
use mm_domain::settings::{ColorMode, UiLanguage};

use super::theme_gallery;
use crate::app::actions::{SetLanguage, SetMode};
use crate::app::i18n::t;
use crate::ui::settings::edits::settings;
use crate::ui::settings::row::SettingRow;
use crate::ui::theme;
use crate::ui::widgets::controls::{Segment, segments, toggle};

/// Text sizes in percent with their names.
const SIZES: [(u8, &str); 4] =
    [(90, "settings.small"), (100, "settings.normal"), (112, "settings.large"), (125, "settings.largest")];

pub struct AppearancePane;

impl Render for AppearancePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(SettingRow::new("settings.language").control(language_choice(cx)))
            .child(SettingRow::new("settings.mode").control(mode_choice(cx)))
            .child(SettingRow::new("settings.theme").below(theme_gallery(window, cx)))
            .child(spines(cx))
            .child(text_size(cx))
            .child(animations(cx))
    }
}

/// The names of the languages are the same in every language.
pub fn language_choice(cx: &App) -> impl IntoElement + use<> {
    let current = settings(cx).appearance.language;
    let choice = |language, key| {
        Segment::new(t(key), language == current, move |window, cx| {
            window.dispatch_action(Box::new(SetLanguage(language)), cx);
        })
    };
    let choices = vec![
        choice(UiLanguage::System, "language.system"),
        choice(UiLanguage::English, "language.english"),
        choice(UiLanguage::German, "language.german"),
    ];
    segments("language", t("settings.language"), choices, cx)
}

pub fn mode_choice(cx: &App) -> impl IntoElement + use<> {
    let current = settings(cx).appearance.color_mode;
    let choice = |mode, key| {
        Segment::new(t(key), mode == current, move |window, cx| {
            window.dispatch_action(Box::new(SetMode(mode)), cx);
        })
    };
    let choices = vec![
        choice(ColorMode::System, "theme.system"),
        choice(ColorMode::Light, "theme.light"),
        choice(ColorMode::Dark, "theme.dark"),
    ];
    segments("mode", t("settings.mode"), choices, cx)
}

fn spines(cx: &App) -> SettingRow {
    let read_up = settings(cx).appearance.spines_read_up;
    let choice =
        |key, up| Segment::new(t(key), read_up == up, move |_, cx| theme::change(cx, |look| look.spines_read_up = up));
    let choices = vec![choice("settings.spines_down", false), choice("settings.spines_up", true)];
    SettingRow::new("settings.spines").detail(t("settings.spines_detail")).control(segments(
        "spines",
        t("settings.spines"),
        choices,
        cx,
    ))
}

fn text_size(cx: &App) -> SettingRow {
    let current = settings(cx).appearance.text_scale;
    let nearest = SIZES.iter().min_by_key(|(percent, _)| percent.abs_diff(current)).map(|(percent, _)| *percent);
    let choice = |(percent, key): (u8, &'static str)| {
        Segment::new(t(key), Some(percent) == nearest, move |_, cx| {
            theme::change(cx, |look| look.text_scale = percent);
        })
    };
    SettingRow::new("settings.text_size").control(segments(
        "text-size",
        t("settings.text_size"),
        SIZES.map(choice).into(),
        cx,
    ))
}

fn animations(cx: &App) -> SettingRow {
    let title = "settings.animations";
    let on = settings(cx).appearance.animations;
    SettingRow::new(title)
        .detail(t("settings.animations_detail"))
        .control(toggle(title, t(title), on, cx).on_change(|on, _, cx| theme::change(cx, |look| look.animations = *on)))
}
