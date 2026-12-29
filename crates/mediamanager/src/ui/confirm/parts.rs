//! Small parts of the question: names and colours of the changes, and the lines of a text.

use std::path::Path;

use gpui_kit::component::scroll::{Scrollbar, ScrollbarHandle};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, FontWeight, Hsla, IntoElement, ParentElement as _, Styled as _, div, px};
use mm_app::FileChangeKind;

use super::diff::Line;
use crate::app::i18n::{number, t, tr};
use crate::ui::theme::theme;

pub fn bar<H: ScrollbarHandle + Clone>(handle: &H) -> impl IntoElement + use<H> {
    div().absolute().inset_0().child(Scrollbar::vertical(handle))
}

pub fn blank() -> AnyElement {
    div().into_any_element()
}

pub fn draw(line: &Line, cx: &App) -> AnyElement {
    let theme = theme(cx);
    let colors = &theme.colors;
    let (sign, text, color) = match line {
        Line::Same(text) => (" ", text.clone(), None),
        Line::Added(text) => ("+", text.clone(), Some(colors.diff_add)),
        Line::Removed(text) => ("−", text.clone(), Some(colors.diff_cut)),
        Line::Hidden(count) => {
            let key = if *count == 1 { "confirm.hidden_one" } else { "confirm.hidden" };
            let text = format!("⋯ {}", tr(key, &[("n", &number(*count))]));
            return div().px(px(10.)).py(px(4.)).text_color(colors.text_muted).child(text).into_any_element();
        }
    };
    div()
        .flex()
        .w_full()
        .px(px(10.))
        .when_some(color, gpui_kit::Styled::bg)
        .child(div().flex_none().w(px(18.)).font_weight(FontWeight::BOLD).child(sign))
        .child(div().flex_1().min_w_0().child(text))
        .into_any_element()
}

pub fn kind_name(kind: &FileChangeKind) -> (u8, &'static str) {
    match kind {
        FileChangeKind::New => (0, t("confirm.new")),
        FileChangeKind::Replaced => (1, t("confirm.replaced")),
        FileChangeKind::Moved(_) => (2, t("confirm.moved")),
        FileChangeKind::Trashed => (3, t("confirm.trashed")),
        FileChangeKind::Left => (4, t("confirm.left")),
        FileChangeKind::Deleted => (5, t("confirm.deleted")),
        FileChangeKind::Tags => (6, t("confirm.tags")),
    }
}

pub fn kind_color(kind: &FileChangeKind, cx: &App) -> Hsla {
    let colors = &theme(cx).colors;
    match kind {
        FileChangeKind::New => colors.ok,
        FileChangeKind::Replaced => colors.warn,
        FileChangeKind::Moved(_) | FileChangeKind::Tags => colors.info,
        FileChangeKind::Trashed | FileChangeKind::Deleted => colors.error,
        FileChangeKind::Left => colors.text_muted,
    }
}

/// The folder with its separator, and the name.
pub fn split(path: &Path) -> (String, String) {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
    let folder = path.parent().filter(|folder| !folder.as_os_str().is_empty());
    (folder.map_or_default(|folder| format!("{}/", folder.display())), name)
}
