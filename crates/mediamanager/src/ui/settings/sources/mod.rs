//! Metadata sources: where titles, plots and images come from, and in which language.

mod key;

pub use key::KeyField;

use std::rc::Rc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px,
};
use mm_app::{TMDB_ATTRIBUTION, TMDB_URL, TVMAZE_ATTRIBUTION, TVMAZE_URL};
use mm_domain::metadata::Provider;

use super::edits::{change_settings, settings};
use super::row::{SettingRow, explanation, section};
use super::{Goal, Group, Show};
use crate::app::i18n::{language, t};
use crate::ui::widgets::controls::{PushButton, Segment, segments, select, toggle};

/// The languages offered for texts, by code.
pub const LANGUAGES: [&str; 22] = [
    "de", "en", "fr", "es", "it", "nl", "pt", "pl", "cs", "da", "sv", "no", "fi", "hu", "tr", "ru", "uk", "ar", "hi",
    "ja", "ko", "zh",
];

/// Countries whose age ratings are offered, with the text key of their name.
const COUNTRIES: [(&str, &str); 14] = [
    ("DE", "country.germany"),
    ("AT", "country.austria"),
    ("CH", "country.switzerland"),
    ("GB", "country.britain"),
    ("US", "country.usa"),
    ("FR", "country.france"),
    ("ES", "country.spain"),
    ("IT", "country.italy"),
    ("NL", "country.netherlands"),
    ("SE", "country.sweden"),
    ("DK", "country.denmark"),
    ("NO", "country.norway"),
    ("CA", "country.canada"),
    ("AU", "country.australia"),
];

pub struct SourcesPane {
    key: Entity<KeyField>,
    show: Show,
}

impl SourcesPane {
    pub fn new(show: Show, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { key: cx.new(|cx| KeyField::new(window, cx)), show }
    }
}

impl Render for SourcesPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let show = Rc::clone(&self.show);
        let to_libraries = PushButton::new("to-libraries", t("settings.libraries"))
            .on_click(move |_, window, cx| show(Goal::Group(Group::Libraries), window, cx));
        let scrape = &settings(cx).scrape;
        div()
            .child(section(t("settings.sources_and_keys"), cx))
            .child(self.key.clone())
            .child(credit("tmdb", TMDB_ATTRIBUTION, TMDB_URL, cx))
            .child(SettingRow::new("settings.tvmaze").detail(t("settings.no_key_needed")))
            .child(credit("tvmaze", TVMAZE_ATTRIBUTION, TVMAZE_URL, cx))
            .child(series_source(&scrape.tv_providers, cx))
            .child(section(t("settings.languages"), cx))
            .child(
                SettingRow::new("settings.metadata_language")
                    .detail(t("settings.metadata_language_per_library"))
                    .control(to_libraries),
            )
            .child(fallback_language(&scrape.fallback_language, cx))
            .child(certification(&scrape.certification_country, cx))
            .child(section(t("settings.own_changes"), cx))
            .child(lock_edited(cx))
    }
}

/// Which source is asked first for series; the other one helps out.
fn series_source(current: &[Provider], cx: &App) -> SettingRow {
    let is_first = |provider| current.first() == Some(&provider);
    let choice = |name: &'static str, first: Provider, second: Provider| {
        Segment::new(name, is_first(first.clone()), move |_, cx| {
            let order = vec![first.clone(), second.clone()];
            change_settings(cx, |settings| settings.scrape.tv_providers = order);
        })
    };
    let choices =
        vec![choice("TMDB", Provider::Tmdb, Provider::Tvmaze), choice("TVmaze", Provider::Tvmaze, Provider::Tmdb)];
    SettingRow::new("settings.series_source").detail(t("settings.series_source_detail")).control(segments(
        "series-source",
        t("settings.series_source"),
        choices,
        cx,
    ))
}

pub fn language_choices(current: &str, on_choose: impl Fn(&'static str, &mut App) + Clone + 'static) -> Vec<Segment> {
    let choice = |code: &'static str| {
        let on_choose = on_choose.clone();
        Segment::new(language(code), code == current, move |_, cx| on_choose(code, cx))
    };
    LANGUAGES.map(choice).into()
}

fn fallback_language(current: &str, cx: &App) -> SettingRow {
    let choices = language_choices(current, |code, cx| {
        change_settings(cx, |settings| code.clone_into(&mut settings.scrape.fallback_language));
    });
    let title = "settings.fallback_language";
    SettingRow::new(title).detail(t("settings.fallback_language_detail")).control(select(title, t(title), choices, cx))
}

fn certification(current: &str, cx: &App) -> SettingRow {
    let choice = |(code, name): (&'static str, &'static str)| {
        Segment::new(t(name), code == current, move |_, cx| {
            change_settings(cx, |settings| code.clone_into(&mut settings.scrape.certification_country));
        })
    };
    let title = "settings.certification";
    let choices = COUNTRIES.map(choice).into();
    SettingRow::new(title).detail(t("settings.certification_detail")).control(select(title, t(title), choices, cx))
}

fn lock_edited(cx: &App) -> SettingRow {
    let title = "settings.lock_edited";
    let on = settings(cx).lock_edited_fields;
    SettingRow::new(title).detail(t("settings.lock_edited_detail")).control(
        toggle(title, t(title), on, cx)
            .on_change(|on, _, cx| change_settings(cx, |settings| settings.lock_edited_fields = *on)),
    )
}

/// The text a source asks for, as it wants it, with its address.
fn credit(id: &'static str, text: &'static str, url: &'static str, cx: &App) -> impl IntoElement + use<> {
    div().flex().items_center().gap(px(8.)).py(px(6.)).child(explanation(text, cx).flex_1()).child(
        PushButton::new(id, url.trim_start_matches("https://").trim_end_matches('/'))
            .quiet()
            .with_icon("external-link")
            .on_click(move |_, _, cx| cx.open_url(url)),
    )
}
