//! Artwork: how the image files are called, how many there are of extra backgrounds, their size and format.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Subscription, Window,
    div, px,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::profile::Profile;

use super::files::{KINDS, image_names};
use super::{Scope, scope_bar, shared};
use crate::app::i18n::{number, t, tr};
use crate::ui::settings::row::{SettingRow, explanation, section};
use crate::ui::widgets::controls::{Segment, input, select, toggle};

/// The endings the app adds by itself.
const ENDINGS: [&str; 5] = [".jpg", ".jpeg", ".png", ".webp", ".tbn"];

pub struct ArtworkPane {
    scope: Entity<Scope>,
    names: Vec<(ArtworkKind, Entity<InputState>)>,
    _subscriptions: Vec<Subscription>,
}

impl ArtworkPane {
    pub fn new(scope: Entity<Scope>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let names = KINDS.map(|kind| (kind, cx.new(|cx| InputState::new(window, cx)))).to_vec();
        let mut subscriptions: Vec<_> = names
            .iter()
            .map(|(kind, state)| {
                let kind = *kind;
                cx.subscribe(state, move |pane: &mut Self, state, event, cx| {
                    if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                        save(*pane.scope.read(cx), kind, &state.read(cx).value(), cx);
                    }
                    cx.notify();
                })
            })
            .collect();
        subscriptions.push(cx.observe_in(&scope, window, |pane, _, window, cx| pane.fill(window, cx)));
        // The window can close while somebody types.
        subscriptions.push(cx.on_release(|pane, cx| {
            let scope = *pane.scope.read(cx);
            for (kind, state) in &pane.names {
                save(scope, *kind, &state.read(cx).value().clone(), cx);
            }
        }));
        let mut pane = Self { scope, names, _subscriptions: subscriptions };
        pane.fill(window, cx);
        pane
    }

    /// Shows the names that are stored.
    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let profile = self.scope.read(cx).profile(cx);
        for (kind, state) in &self.names {
            let names = profile.artwork_names.get(kind).map_or_default(|names| names.join(", "));
            state.update(cx, |state, cx| {
                if state.value() != names {
                    state.set_value(names, window, cx);
                }
            });
        }
        cx.notify();
    }
}

impl Render for ArtworkPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scope = *self.scope.read(cx);
        let profile = scope.profile(cx);
        let rows = self.names.iter().filter(|(kind, _)| profile.artwork.contains(kind)).map(|(kind, state)| {
            let kind = *kind;
            let is_wrong = names(&state.read(cx).value()).is_none();
            let written = image_names(&profile, kind);
            let detail = if written.is_empty() {
                t("settings.not_read").to_owned()
            } else {
                tr("settings.example", &[("names", &written.join(", "))])
            };
            let pane = cx.entity();
            SettingRow::new(kind_text(kind))
                .detail(detail)
                .problem(is_wrong.then(|| t("settings.name_with_slash")))
                .own_value(scope.differs(|profile| profile.artwork_names.get(&kind).cloned(), cx), move |window, cx| {
                    let names = shared(cx).artwork_names.get(&kind).cloned().unwrap_or_default();
                    scope.change(move |profile| set_names(profile, kind, names.clone()), cx);
                    pane.update(cx, |pane, cx| pane.fill(window, cx));
                })
                .control(div().w(px(240.)).child(input(state, cx).aria_label(t(kind_text(kind)))))
        });
        let rows: Vec<_> = rows.collect();
        div()
            .child(scope_bar(&self.scope, cx))
            .child(explanation(t("settings.names_detail"), cx).mt(px(16.)))
            .children(rows)
            .children(profile.artwork.contains(&ArtworkKind::Extrafanart).then(|| extra_rows(scope, &profile, cx)))
            .child(section(t("settings.size_and_format"), cx))
            .child(side_row(scope, &profile, cx))
            .child(jpeg_row(scope, &profile, cx))
    }
}

fn extra_rows(scope: Scope, profile: &Profile, cx: &App) -> impl IntoElement + use<> {
    let count = Choice {
        key: "settings.extra_count",
        values: &[1, 2, 3, 5, 10, 20],
        name: |count| number(usize::from(count)),
        get: |profile| profile.extra_fanart_count,
        set: |profile, count| profile.extra_fanart_count = count,
    };
    let width = Choice {
        key: "settings.extra_width",
        values: &[0, 1280, 1920, 3840],
        name: |width| if width == 0 { t("settings.any_size").to_owned() } else { pixels(width) },
        get: |profile| profile.extra_fanart_min_width,
        set: |profile, width| profile.extra_fanart_min_width = width,
    };
    div()
        .child(section(t("settings.extrafanart"), cx))
        .child(count.row(scope, profile, cx).detail(t("settings.extra_count_detail")))
        .child(width.row(scope, profile, cx).detail(t("settings.extra_width_detail")))
}

fn side_row(scope: Scope, profile: &Profile, cx: &App) -> SettingRow {
    let side = Choice {
        key: "settings.max_side",
        values: &[None, Some(3840), Some(2560), Some(1920), Some(1280)],
        name: |side| side.map_or_else(|| t("settings.original_size").to_owned(), pixels),
        get: |profile| profile.max_image_side,
        set: |profile, side| profile.max_image_side = side,
    };
    side.row(scope, profile, cx).detail(t("settings.max_side_detail"))
}

fn jpeg_row(scope: Scope, profile: &Profile, cx: &App) -> SettingRow {
    let key = "settings.to_jpeg";
    let set = move |on: bool, cx: &mut App| scope.change(move |profile| profile.converts_to_jpeg = on, cx);
    SettingRow::new(key)
        .detail(t("settings.to_jpeg_detail"))
        .own_value(scope.differs(|profile| profile.converts_to_jpeg, cx), move |_, cx| {
            set(shared(cx).converts_to_jpeg, cx);
        })
        .control(toggle(key, t(key), profile.converts_to_jpeg, cx).on_change(move |on, _, cx| set(*on, cx)))
}

fn pixels(count: u32) -> String {
    tr("settings.pixels", &[("n", &count)])
}

/// A number of the profile with a few sensible values.
struct Choice<T: 'static> {
    key: &'static str,
    values: &'static [T],
    name: fn(T) -> String,
    get: fn(&Profile) -> T,
    set: fn(&mut Profile, T),
}

impl<T: Copy + PartialEq + 'static> Choice<T> {
    fn row(self, scope: Scope, profile: &Profile, cx: &App) -> SettingRow {
        let Self { key, values, name, get, set } = self;
        let current = get(profile);
        let choices = values.iter().map(|value| {
            let value = *value;
            let choose = move |_: &mut Window, cx: &mut App| scope.change(move |profile| set(profile, value), cx);
            Segment::new(name(value), value == current, choose)
        });
        SettingRow::new(key)
            .own_value(scope.differs(get, cx), move |_, cx| {
                let value = get(&shared(cx));
                scope.change(move |profile| set(profile, value), cx);
            })
            .control(select(key, t(key), choices.collect(), cx))
    }
}

/// Stores names that are new and possible.
fn save(scope: Scope, kind: ArtworkKind, text: &str, cx: &mut App) {
    let stored = scope.profile(cx).artwork_names.get(&kind).cloned().unwrap_or_default();
    if let Some(names) = names(text).filter(|names| *names != stored) {
        scope.change(move |profile| set_names(profile, kind, names.clone()), cx);
    }
}

/// The names in `text`, separated by commas and without endings. `None` when one points into another folder.
fn names(text: &str) -> Option<Vec<String>> {
    if text.contains(['/', '\\']) {
        return None;
    }
    let names = text.split(',').map(str::trim).filter(|name| !name.is_empty());
    let without_ending = names.map(|name| {
        let lower = name.to_ascii_lowercase();
        let ending = ENDINGS.iter().find(|ending| lower.ends_with(**ending)).map_or(0, |ending| ending.len());
        name[..name.len() - ending].to_owned()
    });
    Some(without_ending.filter(|name| !name.is_empty()).collect())
}

fn set_names(profile: &mut Profile, kind: ArtworkKind, names: Vec<String>) {
    if names.is_empty() {
        profile.artwork_names.remove(&kind);
    } else {
        profile.artwork_names.insert(kind, names);
    }
}

/// The text key of a kind of image.
pub fn kind_text(kind: ArtworkKind) -> &'static str {
    match kind {
        ArtworkKind::Poster => "settings.poster",
        ArtworkKind::Fanart => "settings.backdrop",
        ArtworkKind::Banner => "settings.banner",
        ArtworkKind::Landscape => "settings.landscape",
        ArtworkKind::Thumb => "settings.thumb",
        ArtworkKind::Clearlogo => "settings.logo",
        ArtworkKind::Clearart => "settings.clearart",
        ArtworkKind::Disc => "settings.disc",
        ArtworkKind::Characterart => "settings.characterart",
        ArtworkKind::Keyart => "settings.keyart",
        ArtworkKind::Squareart => "settings.squareart",
        ArtworkKind::Extrafanart => "settings.extrafanart",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_without_their_endings() {
        assert_eq!(names(" cover.JPG, <base>-poster ,, "), Some(vec!["cover".to_owned(), "<base>-poster".to_owned()]));
        assert_eq!(names(""), Some(Vec::new()));
        assert_eq!(names(".jpg"), Some(Vec::new()), "an ending alone is no name");
        assert_eq!(names("../poster"), None);
    }
}
