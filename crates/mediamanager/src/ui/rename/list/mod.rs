//! The old and new names, one row each, drawn only as far as they are on screen.

mod diff;
mod solve;

use std::collections::HashSet;
use std::ops::Range;

use gpui_kit::base::Button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, FontWeight, HighlightStyle, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, StrikethroughStyle, Styled as _, StyledText,
    Window, div, px, uniform_list,
};

use super::model::{TitleChange, reason_key};
use super::page::{Phase, Preview, RenamePage};
use crate::app::i18n::{number, t, tr};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, focus_ring, icon};
use diff::changed;
use solve::solution;

const ROW: f32 = 36.;
const BOX_WIDTH: f32 = 36.;
const ARROW_WIDTH: f32 = 28.;

#[derive(Clone, Copy)]
pub enum Row {
    Title(usize),
    Reason(usize, usize),
    Change(usize, usize),
    Stays(usize, usize),
    Trash(usize, usize),
}

/// Conflicts of one title that get a row of their own.
const REASONS: usize = 3;

pub fn rows(titles: &[TitleChange], closed: &HashSet<usize>) -> Vec<Row> {
    let mut rows = Vec::new();
    for (index, title) in titles.iter().enumerate() {
        rows.push(Row::Title(index));
        rows.extend((0..title.conflicts.len().min(REASONS)).map(|reason| Row::Reason(index, reason)));
        if !closed.contains(&index) {
            rows.extend((0..title.changes.len()).map(|change| Row::Change(index, change)));
            rows.extend((0..title.stays.len()).map(|file| Row::Stays(index, file)));
            rows.extend((0..title.trash.len()).map(|file| Row::Trash(index, file)));
        }
    }
    rows
}

/// "Now" and "New", and the switch that opens or closes all titles.
pub fn header(preview: &Preview, cx: &mut Context<RenamePage>) -> AnyElement {
    let theme = theme(cx);
    let all_closed = preview.closed.len() == preview.titles.len();
    let label = if all_closed { t("rename.expand_all") } else { t("rename.collapse_all") };
    let toggle = PushButton::new("expand-all", label).quiet().on_click(cx.listener(move |page, _, _, cx| {
        page.change(cx, |preview| {
            preview.closed = if all_closed { HashSet::new() } else { (0..preview.titles.len()).collect() };
        });
    }));
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(36.))
        .pl(px(20. + BOX_WIDTH + 24.))
        .pr(px(20.))
        .font_weight(FontWeight::BOLD)
        .border_b_1()
        .border_color(theme.colors.line)
        .child(div().flex_1().flex_basis(px(0.)).child(t("rename.now")))
        .child(div().w(px(ARROW_WIDTH)).flex_none())
        .child(div().flex_1().flex_basis(px(0.)).child(t("rename.new")))
        .child(toggle)
        .into_any_element()
}

pub fn list(page: &RenamePage, preview: &Preview, cx: &mut Context<RenamePage>) -> AnyElement {
    let draw = cx.processor(|page: &mut RenamePage, range: Range<usize>, _: &mut Window, cx| {
        let Phase::Preview(preview) = &page.phase else { return Vec::new() };
        let rows = range.filter_map(|index| preview.rows.get(index).copied());
        rows.map(|row| draw_row(page, preview, row, cx)).collect()
    });
    uniform_list("rename-list", preview.rows.len(), draw).track_scroll(&page.scroll).flex_1().into_any_element()
}

fn draw_row(page: &RenamePage, preview: &Preview, row: Row, cx: &mut Context<RenamePage>) -> AnyElement {
    match row {
        Row::Title(title) => title_row(preview, title, cx),
        Row::Reason(title, reason) => reason_row(page, preview, title, reason, cx),
        Row::Change(title, change) => change_row(preview, title, change, cx),
        Row::Stays(title, file) => stays_row(preview, title, file, cx),
        Row::Trash(title, file) => trash_row(preview, title, file, cx),
    }
}

fn line(cx: &App) -> gpui_kit::Div {
    let theme = theme(cx);
    div().flex().items_center().w_full().h(px(ROW)).px(px(20.)).border_b_1().border_color(theme.colors.line)
}

fn title_row(preview: &Preview, index: usize, cx: &mut Context<RenamePage>) -> AnyElement {
    let theme = theme(cx);
    let title = &preview.titles[index];
    let can_run = title.can_run(&preview.plan);
    let is_in = can_run && !preview.left_out.contains(&index);
    let is_closed = preview.closed.contains(&index);
    let selector = format!("rename-title {}", title.name);
    let check = Button::new(("take", index))
        .debug_selector(move || format!("take {index}"))
        .accessibility_label(tr(if is_in { "rename.take_out" } else { "rename.take_in" }, &[("name", &title.name)]))
        .disabled(!can_run)
        .flex_none()
        .size(px(20.))
        .border_2()
        .rounded(theme.radius_control.min(px(4.)))
        .border_color(theme.colors.line_strong)
        .bg(theme.colors.surface_raised)
        .focus_visible(|style| style.shadow(focus_ring(&theme)))
        .when(is_in, |button| button.child(icon("check", px(14.))))
        .on_click(cx.listener(move |page, _, _, cx| {
            page.change(cx, |preview| {
                if !preview.left_out.remove(&index) {
                    preview.left_out.insert(index);
                }
            });
        }));
    let key = if title.file_count() == 1 { "rename.files_one" } else { "rename.files" };
    let mut files = if can_run { tr(key, &[("n", &number(title.file_count()))]) } else { t("rename.stays").to_owned() };
    if !title.trash.is_empty() {
        files = tr("rename.and_trash", &[("files", &files), ("n", &number(title.trash.len()))]);
    }
    let label = if is_closed { t("rename.expand") } else { t("rename.collapse") };
    let fold = PushButton::icon(("fold", index), if is_closed { "chevron-right" } else { "chevron-down" }, label)
        .on_click(cx.listener(move |page, _, _, cx| {
            page.change(cx, |preview| {
                if !preview.closed.remove(&index) {
                    preview.closed.insert(index);
                }
            });
        }));
    line(cx)
        .debug_selector(move || selector)
        .gap(px(12.))
        .bg(theme.colors.surface_sunken)
        .child(div().w(px(BOX_WIDTH)).flex_none().flex().items_center().child(check))
        .when(!title.conflicts.is_empty(), |row| {
            row.child(icon("triangle-alert", px(16.)).text_color(theme.colors.error))
        })
        .child(div().min_w_0().truncate().font_weight(FontWeight::BOLD).child(title.name.clone()))
        .child(div().flex_none().text_color(theme.colors.text_muted).child(files))
        .child(div().flex_1())
        .child(fold)
        .into_any_element()
}

fn reason_row(
    page: &RenamePage,
    preview: &Preview,
    index: usize,
    reason: usize,
    cx: &mut Context<RenamePage>,
) -> AnyElement {
    let theme = theme(cx);
    let conflict = &preview.titles[index].conflicts[reason];
    let text = t(reason_key(conflict.reason));
    let id = index * REASONS + reason;
    let solution = solution(page, preview, index, conflict, id, cx);
    let path: SharedString = conflict.path.display().to_string().into();
    line(cx)
        .debug_selector(move || format!("reason {index}"))
        .gap(px(12.))
        .pl(px(20. + BOX_WIDTH + 12.))
        .child(div().flex_none().font_weight(FontWeight::BOLD).text_color(theme.colors.error).child(text))
        .child(
            div()
                .id(("conflict-path", id))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme.colors.text_muted)
                .child(path.clone())
                .tooltip(move |window, cx| Tooltip::new(path.clone()).build(window, cx)),
        )
        .children(solution)
        .into_any_element()
}

fn change_row(preview: &Preview, index: usize, change: usize, cx: &mut Context<RenamePage>) -> AnyElement {
    let title = &preview.titles[index];
    let at = change;
    let change = &title.changes[at];
    let (from, to) = title.sides(change);
    let look = ChangeLook {
        kind: if change.is_folder { LineKind::Folder } else { LineKind::File },
        has_conflict: change.conflicted,
        is_off: change.conflicted || preview.left_out.contains(&index),
    };
    change_line(index * 100_000 + at, &from, &to, look, cx)
        .debug_selector(move || format!("change {index} {at}"))
        .into_any_element()
}

/// A file of a merged movie that keeps its place, beside the word that says so.
fn stays_row(preview: &Preview, index: usize, file: usize, cx: &App) -> AnyElement {
    let title = &preview.titles[index];
    let look = ChangeLook { is_off: true, ..ChangeLook::default() };
    let path = title.stays[file].display().to_string();
    change_line(index * 100_000 + title.changes.len() + file, &path, t("rename.left"), look, cx)
        .debug_selector(move || format!("stays {index} {file}"))
        .into_any_element()
}

/// An unwanted file, beside the word for where it goes.
fn trash_row(preview: &Preview, index: usize, file: usize, cx: &App) -> AnyElement {
    let title = &preview.titles[index];
    let is_out = preview.left_out.contains(&index);
    let look = ChangeLook { is_off: is_out, kind: LineKind::Trash, ..ChangeLook::default() };
    let text = if is_out { t("rename.left") } else { t("rename.to_trash") };
    let id = index * 100_000 + title.changes.len() + title.stays.len() + file;
    change_line(id, &title.trash[file].display().to_string(), text, look, cx)
        .debug_selector(move || format!("trash {index} {file}"))
        .into_any_element()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LineKind {
    #[default]
    File,
    Folder,
    /// The new side is no name but says that the file goes to the Trash.
    Trash,
    /// The old side has all names of a file that is at none of them.
    Missing,
}

#[derive(Clone, Copy, Default)]
pub struct ChangeLook {
    pub kind: LineKind,
    pub has_conflict: bool,
    /// It keeps its name, so the differences do not matter.
    pub is_off: bool,
}

/// An old and a new name beside each other, with their differences marked. `id` tells the lines of a list apart.
pub fn change_line(id: usize, from: &str, to: &str, look: ChangeLook, cx: &App) -> gpui_kit::Div {
    let theme = theme(cx);
    let (removed, added) = if look.is_off || matches!(look.kind, LineKind::Trash | LineKind::Missing) {
        Default::default()
    } else {
        changed(from, to)
    };
    let cut = HighlightStyle {
        background_color: Some(theme.colors.diff_cut),
        strikethrough: Some(StrikethroughStyle { thickness: px(1.), color: None }),
        ..Default::default()
    };
    let fresh = HighlightStyle {
        background_color: Some(theme.colors.diff_add),
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    let side = |name: &'static str, text: &str, marks: Vec<Range<usize>>, style: HighlightStyle| {
        let full: SharedString = text.to_owned().into();
        div()
            .id((name, id))
            .flex_1()
            .flex_basis(px(0.))
            .min_w_0()
            .truncate()
            .child(StyledText::new(full.clone()).with_highlights(marks.into_iter().map(|mark| (mark, style))))
            .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
    };
    let kind = match look.kind {
        LineKind::File => "file",
        LineKind::Folder => "folder",
        LineKind::Trash => "trash-2",
        LineKind::Missing => "triangle-alert",
    };
    line(cx)
        .gap(px(12.))
        .when(look.kind == LineKind::Folder, |row| row.font_weight(FontWeight::SEMIBOLD))
        .when(look.has_conflict, |row| row.bg(theme.colors.error.opacity(0.08)))
        .when(look.is_off, |row| row.text_color(theme.colors.text_muted))
        .child(
            div()
                .w(px(BOX_WIDTH))
                .flex_none()
                .flex()
                .justify_end()
                .child(icon(kind, px(16.)).text_color(theme.colors.text_muted)),
        )
        .child(side("old", from, removed, cut))
        .child(div().w(px(ARROW_WIDTH - 12.)).flex_none().child(icon("arrow-right", px(16.))))
        .child(side("new", to, added, fresh))
}
