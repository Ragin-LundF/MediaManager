//! Videos that the scan could not give to a title, and what to do about them.

use std::ops::Range;
use std::path::{Path, PathBuf};

use gpui_kit::{
    AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _,
    Window, div, px, uniform_list,
};
use mm_domain::library::{Library, LibraryKind};

use super::{LibraryView, SIDE};
use crate::app::backend::Backend;
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, icon};
use crate::ui::widgets::toast;

impl LibraryView {
    pub(super) fn unassigned<'a>(&self, cx: &'a App) -> &'a [PathBuf] {
        LibraryData::global(cx).shelf(self.library).map_or(&[], |shelf| &shelf.unassigned)
    }

    /// Whether they take the place of the titles: when the user wants it, or when there is nothing else.
    pub(super) fn lists_unassigned(&self, cx: &App) -> bool {
        let is_all = self.is_arranged && self.titles.is_empty();
        (self.wants_unassigned || is_all) && !self.unassigned(cx).is_empty()
    }

    pub(super) fn show_unassigned(&mut self, wanted: bool, cx: &mut Context<Self>) {
        self.wants_unassigned = wanted;
        self.selection.clear();
        cx.notify();
    }

    pub(super) fn unassigned_list(&self, library: &Library, cx: &mut Context<Self>) -> AnyElement {
        let is_tv = library.kind == LibraryKind::Tv;
        let help = if is_tv { t("unassigned.help_shows") } else { t("unassigned.help_movies") };
        let reason = if is_tv { t("unassigned.reason_shows") } else { t("unassigned.reason_movies") };
        let rows = cx.processor(move |view, rows: Range<usize>, _, cx| {
            let videos = view.unassigned(cx);
            rows.filter_map(|index| Some(row(index, videos.get(index)?, reason, cx))).collect::<Vec<_>>()
        });
        let theme = theme(cx);
        div()
            .debug_selector(|| "unassigned".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(20.))
                    .px(px(SIDE))
                    .pt(px(8.))
                    .pb(px(16.))
                    .child(div().flex_1().min_w_0().max_w(px(720.)).text_size(theme.text.body).child(help))
                    .child(self.scan_button("unassigned-scan", t("library.scan"), false, cx)),
            )
            .child(uniform_list("unassigned", self.unassigned(cx).len(), rows).flex_1())
            .into_any_element()
    }
}

fn row(index: usize, video: &Path, reason: &'static str, cx: &App) -> AnyElement {
    let theme = theme(cx);
    let name = video.file_name().unwrap_or(video.as_os_str()).to_string_lossy().into_owned();
    let folder = video.parent().map_or_default(|folder| folder.display().to_string());
    let path = video.to_owned();
    let line = div()
        .flex()
        .items_center()
        .h(px(56.))
        .gap(px(14.))
        .border_t_1()
        .border_color(theme.colors.line)
        .child(icon("film", px(18.)).text_color(theme.colors.text_muted))
        .child(
            div().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(name)).child(
                div()
                    .truncate()
                    .text_size(theme.text.small)
                    .text_color(theme.colors.text_muted)
                    .child(format!("{reason} · {folder}")),
            ),
        )
        .child(
            PushButton::new(("reveal", index), t("movie.reveal"))
                .with_icon("folder-open")
                .quiet()
                .on_click(move |_, window, cx| reveal(&path, window, cx)),
        );
    div().w_full().px(px(SIDE)).child(line).into_any_element()
}

fn reveal(path: &Path, window: &mut Window, cx: &mut App) {
    if Backend::app(cx).is_none() {
        toast(t("command.demo"), window, cx);
    } else if path.exists() {
        cx.reveal_path(path);
    } else {
        toast(t("error.not_found"), window, cx);
    }
}
