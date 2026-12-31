//! Metadata sources: where titles, plots and images come from, and in which language.

mod key;
mod order;
mod subtitles;

pub use key::{KeyChanged, KeyField, Service, TMDB};

use std::rc::Rc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px,
};
use mm_app::{
    DISCOGS_ATTRIBUTION, DISCOGS_URL, FANART_TV_ATTRIBUTION, FANART_TV_URL, MUSICBRAINZ_ATTRIBUTION, MUSICBRAINZ_URL,
    OMDB_ATTRIBUTION, OMDB_URL, OPENSUBTITLES_ATTRIBUTION, OPENSUBTITLES_URL, THEAUDIODB_ATTRIBUTION, THEAUDIODB_URL,
    TMDB_ATTRIBUTION, TMDB_URL, TVDB_ATTRIBUTION, TVDB_URL, TVMAZE_ATTRIBUTION, TVMAZE_URL,
};

use mm_domain::languages::{LANGUAGES, subtitle_languages};
use subtitles::SubtitleRows;

use super::edits::{change_settings, settings};
use super::row::{SettingRow, explanation, section};
use super::{Goal, Group, Show};
use crate::app::i18n::{language, t};
use crate::ui::widgets::controls::{PushButton, Segment, segments, select, toggle};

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
    tmdb: Entity<KeyField>,
    tvdb: Entity<KeyField>,
    fanart: Entity<KeyField>,
    omdb: Entity<KeyField>,
    audiodb: Entity<KeyField>,
    discogs: Entity<KeyField>,
    subtitles: Entity<SubtitleRows>,
    show: Show,
}

impl SourcesPane {
    pub fn new(show: Show, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subtitles = cx.new(|cx| SubtitleRows::new(window, cx));
        let mut key = |service| cx.new(|cx| KeyField::new(service, window, cx));
        Self {
            tmdb: key(&TMDB),
            tvdb: key(&key::TVDB),
            fanart: key(&key::FANART_TV),
            omdb: key(&key::OMDB),
            audiodb: key(&key::THEAUDIODB),
            discogs: key(&key::DISCOGS),
            subtitles,
            show,
        }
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
            .child(explanation(t("settings.key_storage"), cx))
            .child(self.tmdb.clone())
            .child(credit("tmdb", TMDB_ATTRIBUTION, TMDB_URL, cx))
            .child(self.tvdb.clone())
            .child(credit("tvdb", TVDB_ATTRIBUTION, TVDB_URL, cx))
            .child(self.fanart.clone())
            .child(credit("fanart", FANART_TV_ATTRIBUTION, FANART_TV_URL, cx))
            .child(self.omdb.clone())
            .child(credit("omdb", OMDB_ATTRIBUTION, OMDB_URL, cx))
            .child(SettingRow::new("settings.tvmaze").detail(t("settings.no_key_needed")))
            .child(credit("tvmaze", TVMAZE_ATTRIBUTION, TVMAZE_URL, cx))
            .child(SettingRow::new("settings.musicbrainz").detail(t("settings.musicbrainz_detail")))
            .child(credit("musicbrainz", MUSICBRAINZ_ATTRIBUTION, MUSICBRAINZ_URL, cx))
            .child(self.audiodb.clone())
            .child(credit("audiodb", THEAUDIODB_ATTRIBUTION, THEAUDIODB_URL, cx))
            .child(self.discogs.clone())
            .child(credit("discogs", DISCOGS_ATTRIBUTION, DISCOGS_URL, cx))
            .child(section(t("settings.combining"), cx))
            .children(order::rows(scrape, cx))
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
            .child(section(t("settings.trailers"), cx))
            .child(trailers_after_match(cx))
            .child(trailer_quality(cx))
            .child(section(t("settings.subtitles"), cx))
            .child(self.subtitles.clone())
            .child(credit("subtitles", OPENSUBTITLES_ATTRIBUTION, OPENSUBTITLES_URL, cx))
    }
}

pub fn language_choices(current: &str, on_choose: impl Fn(&'static str, &mut App) + Clone + 'static) -> Vec<Segment> {
    choices(LANGUAGES, current, on_choose)
}

/// Like [`language_choices`], with the regions that subtitles differ in.
pub fn subtitle_language_choices(
    current: &str,
    on_choose: impl Fn(&'static str, &mut App) + Clone + 'static,
) -> Vec<Segment> {
    choices(subtitle_languages(), current, on_choose)
}

fn choices(
    codes: impl IntoIterator<Item = &'static str>,
    current: &str,
    on_choose: impl Fn(&'static str, &mut App) + Clone + 'static,
) -> Vec<Segment> {
    let choice = |code: &'static str| {
        let on_choose = on_choose.clone();
        Segment::new(language(code), code == current, move |_, cx| on_choose(code, cx))
    };
    codes.into_iter().map(choice).collect()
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

fn trailers_after_match(cx: &App) -> SettingRow {
    let title = "settings.trailer_after_match";
    let switch = toggle(title, t(title), settings(cx).trailers.after_match, cx)
        .on_change(|on, _, cx| change_settings(cx, |settings| settings.trailers.after_match = *on));
    SettingRow::new(title).detail(t("settings.trailer_after_match_detail")).control(switch)
}

fn trailer_quality(cx: &App) -> SettingRow {
    let title = "settings.trailer_quality";
    let current = settings(cx).trailers.max_height;
    let choices = [720, 1080, 2160].map(|height| {
        Segment::new(format!("{height}p"), height == current, move |_, cx| {
            change_settings(cx, |settings| settings.trailers.max_height = height);
        })
    });
    let control = segments("trailer-quality", t(title), choices.into(), cx);
    SettingRow::new(title).detail(t("settings.trailer_quality_detail")).control(control)
}

/// The text a source asks for, as it wants it, with its address.
fn credit(id: &'static str, text: &'static str, url: &'static str, cx: &App) -> impl IntoElement + use<> {
    div().flex().items_center().gap(px(8.)).py(px(6.)).child(explanation(text, cx).flex_1().min_w_0()).child(
        PushButton::new(id, url.trim_start_matches("https://").trim_end_matches('/'))
            .quiet()
            .with_icon("external-link")
            .on_click(move |_, _, cx| cx.open_url(url)),
    )
}
