//! What is written for the media servers and how files are named: the rules every library shares, or its own.

mod artwork;
mod files;
mod renaming;
mod servers;
mod tree;

pub use artwork::{ArtworkPane, kind_text};
pub use files::KINDS;
pub use renaming::RenamingPane;
pub use servers::ServersPane;

use gpui_kit::{App, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, div, px};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::LibraryId;
use mm_domain::library::LibraryKind;
use mm_domain::profile::Profile;

use super::edits::{self, change_library, change_settings};
use super::row::{SettingRow, explanation};
use crate::app::i18n::{t, tr};
use crate::app::library_data::LibraryData;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, Segment, icon, select};

/// Whose rules the window shows: those of one library, or the shared ones.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Scope(pub Option<LibraryId>);

impl Scope {
    /// The rules in force: a library without its own uses the shared ones.
    pub fn profile(self, cx: &App) -> Profile {
        self.own(cx).unwrap_or_else(|| shared(cx))
    }

    fn own(self, cx: &App) -> Option<Profile> {
        edits::library(self.0?, cx)?.profile
    }

    /// Whether `part` of the library's own rules is not as shared.
    pub fn differs<T: PartialEq>(self, part: impl Fn(&Profile) -> T, cx: &App) -> bool {
        self.own(cx).is_some_and(|own| part(&own) != part(&shared(cx)))
    }

    /// Changes the rules. A library that used the shared ones gets its own, which start as a copy.
    pub fn change(self, edit: impl Fn(&mut Profile) + 'static, cx: &mut App) {
        let Some(id) = self.0 else {
            change_settings(cx, |settings| edit(&mut settings.default_profile));
            return;
        };
        let start = shared(cx);
        change_library(id, move |library| edit(library.profile.get_or_insert_with(|| start.clone())), cx);
    }
}

pub fn shared(cx: &App) -> Profile {
    edits::settings(cx).default_profile.clone()
}

/// A switch for a kind of image.
pub fn set_kind(profile: &mut Profile, kind: ArtworkKind, on: bool) {
    if on {
        profile.artwork.insert(kind);
    } else {
        profile.artwork.remove(&kind);
    }
}

/// Chooses the library, and says where its rules come from.
fn scope_bar(scope: &Entity<Scope>, cx: &App) -> impl IntoElement + use<> {
    let current = *scope.read(cx);
    // No rule is about music.
    let libraries = LibraryData::global(cx).libraries().iter().filter(|library| library.kind != LibraryKind::Music);
    let choice = |name: String, id: Option<LibraryId>| {
        let scope = scope.clone();
        Segment::new(name, current.0 == id, move |_, cx| {
            scope.update(cx, |scope, cx| {
                scope.0 = id;
                cx.notify();
            });
        })
    };
    let names = libraries.map(|library| {
        let has_own = library.profile.is_some();
        let name =
            if has_own { tr("settings.own_rules_mark", &[("name", &library.name)]) } else { library.name.clone() };
        choice(name, Some(library.id))
    });
    let choices = std::iter::once(choice(t("settings.all_libraries").to_owned(), None)).chain(names).collect();
    let row = SettingRow::new("settings.scope").detail(t("settings.scope_detail")).control(select(
        "scope",
        t("settings.scope"),
        choices,
        cx,
    ));
    div().child(row).children(current.0.and_then(|id| whose_rules(id, cx)))
}

fn whose_rules(id: LibraryId, cx: &App) -> Option<impl IntoElement + use<>> {
    let library = edits::library(id, cx)?;
    let theme = theme(cx);
    let has_own = library.profile.is_some();
    let (title, detail, button) = if has_own {
        ("settings.has_own_rules", "settings.has_own_rules_detail", "settings.use_shared_rules")
    } else {
        ("settings.uses_shared_rules", "settings.uses_shared_rules_detail", "settings.use_own_rules")
    };
    let text = div()
        .flex_1()
        .min_w_0()
        .child(div().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(tr(title, &[("name", &library.name)])))
        .child(explanation(t(detail), cx));
    let button = PushButton::new("whose-rules", t(button)).on_click(move |_, _, cx| {
        let start = shared(cx);
        change_library(id, move |library| library.profile = (!has_own).then(|| start.clone()), cx);
    });
    Some(
        div()
            .debug_selector(move || (if has_own { "own rules" } else { "shared rules" }).into())
            .flex()
            .items_center()
            .gap(px(14.))
            .my(px(12.))
            .px(px(14.))
            .py(px(10.))
            .rounded(theme.radius_panel)
            .bg(theme.colors.selected)
            .child(icon(if has_own { "text-cursor-input" } else { "library" }, px(16.)))
            .child(text)
            .child(button),
    )
}
