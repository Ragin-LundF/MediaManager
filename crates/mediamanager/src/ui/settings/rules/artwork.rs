//! Artwork: how the image files are called.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Subscription, Window,
    div, px,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::profile::Profile;

use super::files::{KINDS, image_names};
use super::{Scope, scope_bar, shared};
use crate::app::i18n::{t, tr};
use crate::ui::settings::row::{SettingRow, explanation};
use crate::ui::widgets::controls::input;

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
