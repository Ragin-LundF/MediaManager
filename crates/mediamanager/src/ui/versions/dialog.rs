//! The versions of one movie, with their names.

use std::cell::Cell;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogContent;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Styled as _, Window, div, px, relative,
};
use mm_domain::files::MediaFile;
use mm_domain::ids::{LibraryId, MediaFileId, MovieId};
use mm_domain::movies::Movie;

use super::{description, videos};
use crate::app::commands::{self, Command};
use crate::app::i18n::{t, tr};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton, input};
use crate::ui::widgets::media::{version_names, versions};
use crate::ui::widgets::{choices, toast};

struct Version {
    name: Entity<InputState>,
    shown_name: String,
    parts: Vec<MediaFile>,
}

struct Versions {
    library: LibraryId,
    movie: MovieId,
    list: Vec<Version>,
    /// Of the dialog itself: Enter confirms, instead of pressing the first button.
    focus: FocusHandle,
}

pub fn open(library: LibraryId, movie: &Movie, window: &mut Window, cx: &mut App) {
    let files = videos(&movie.files);
    let versions = versions(&files);
    let names = version_names(&versions);
    let versions = versions.into_iter().zip(names).map(|(parts, shown_name)| Version {
        name: cx.new(|cx| InputState::new(window, cx).default_value(shown_name.clone())),
        shown_name,
        parts: parts.into_iter().cloned().collect(),
    });
    let list = versions.collect();
    let view = cx.new(|cx| Versions { library, movie: movie.id, list, focus: cx.focus_handle() });
    let title = tr("versions.title", &[("name", &movie.metadata.title)]);
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            view.read(cx).focus.clone().focus(window, cx);
        }
        let (on_enter, on_click) = (view.clone(), view.clone());
        let blocked = commands::no_changes(library, cx);
        let buttons = choices()
            .child(PushButton::new("cancel", t("common.cancel")).on_click(|_, window, cx| window.close_dialog(cx)))
            .child(PushButton::new("save-versions", t("versions.save")).primary().hint(blocked).on_click(
                move |_, window, cx| {
                    window.close_dialog(cx);
                    save(&on_click, window, cx);
                },
            ));
        let content = view.clone();
        dialog
            .w(px(620.))
            .rounded(theme(cx).radius_panel)
            .title(title.clone())
            .footer(buttons)
            .on_ok(move |_, window, cx| {
                if blocked.is_none() {
                    save(&on_enter, window, cx);
                }
                blocked.is_none()
            })
            .content(move |body: DialogContent, _, _| body.child(content.clone()))
    });
}

/// All names that changed at once, so that two versions can swap theirs.
fn save(view: &Entity<Versions>, window: &mut Window, cx: &mut App) {
    let Versions { library, movie, list, .. } = view.read(cx);
    let (library, movie) = (*library, *movie);
    let changed: Vec<(MediaFileId, String)> = list
        .iter()
        .filter_map(|version| {
            let name = version.name.read(cx).value().trim().to_owned();
            (name != version.shown_name).then_some((version.parts.first()?.id, name))
        })
        .collect();
    if !changed.is_empty() {
        commands::run(Command::NameVersions(library, movie, changed), window, cx);
    }
}

impl Render for Versions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let blocked = commands::no_changes(self.library, cx);
        let rows = self.list.iter().enumerate().map(|(index, version)| {
            let parts: Vec<&MediaFile> = version.parts.iter().collect();
            let split = version.parts.first().map(|video| Command::Split(self.library, self.movie, video.id));
            let button =
                PushButton::new(("split", index), t("versions.split")).hint(blocked).on_click(move |_, window, cx| {
                    let Some(command) = split.clone() else { return };
                    window.close_dialog(cx);
                    commands::run(command, window, cx);
                    toast(t("versions.split_done"), window, cx);
                });
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .py(px(12.))
                .border_t_1()
                .border_color(theme.colors.line)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().flex_1().min_w_0().child(input(&version.name, cx).aria_label(t("versions.name"))))
                        .child(button),
                )
                .child(description(&parts, cx))
        });
        div()
            .focus_area("versions-list", t("duplicates.versions"), &self.focus)
            .debug_selector(|| "versions-list".into())
            .flex()
            .flex_col()
            .child(
                div()
                    .mb(px(14.))
                    .text_color(theme.colors.text_muted)
                    .line_height(relative(1.5))
                    .child(t("versions.text")),
            )
            .children(rows)
    }
}
