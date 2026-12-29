//! The entries in sections, drawn only as far as they are on screen.

use std::ops::Range;

use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Toggled, Window, div, px, uniform_list,
};
use mm_app::LeftoverKind;

use super::{CleanUpPage, Entry, Found, PADDING, Phase};
use crate::app::i18n::{number, size, t, tr};
use crate::app::library_data::LibraryData;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, icon};
use crate::ui::widgets::media::reveal;

const ROW: f32 = 36.;
const LIBRARY: f32 = 130.;
const FILES: f32 = 90.;
const SIZE: f32 = 80.;
const FOLD: f32 = 32.;
/// Of the button at the end of an entry.
const REVEAL: f32 = 32.;
/// Below the name of the entry.
const INDENT: f32 = PADDING + 18. + 12. + FOLD + 12.;

pub enum Row {
    /// All entries of one kind.
    Section(LeftoverKind, Range<usize>),
    Entry(usize),
    /// Something in the folder of an entry: the index of the entry, and its place in the content.
    Content(usize, usize),
}

/// The entries come sorted by kind.
pub fn rows(entries: &[Entry]) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut start = 0;
    for section in entries.chunk_by(|a, b| a.leftover.kind == b.leftover.kind) {
        let range = start..start + section.len();
        start = range.end;
        rows.push(Row::Section(section[0].leftover.kind, range.clone()));
        for index in range {
            rows.push(Row::Entry(index));
            if entries[index].is_open {
                rows.extend((0..entries[index].leftover.content().count()).map(|place| Row::Content(index, place)));
            }
        }
    }
    rows
}

/// A box with a tick, a line for some of several (`None`), or nothing.
pub fn tick(is_ticked: Option<bool>, cx: &App) -> Div {
    let theme = theme(cx);
    let mark = match is_ticked {
        Some(true) => Some(icon("check", px(13.))),
        Some(false) => None,
        None => Some(icon("minus", px(13.))),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(18.))
        .border_1()
        .rounded(theme.radius_control.min(px(4.)))
        .border_color(if mark.is_some() { theme.colors.accent } else { theme.colors.line_strong })
        .when(mark.is_some(), |square| square.bg(theme.colors.accent).text_color(theme.colors.on_accent))
        .children(mark)
}

impl CleanUpPage {
    pub(super) fn list(&self, found: &Found, cx: &mut Context<Self>) -> AnyElement {
        let draw = cx.processor(|page: &mut Self, range: Range<usize>, _: &mut Window, cx| {
            let Phase::Found(found) = &page.phase else { return Vec::new() };
            range.filter_map(|row| draw_row(found, row, cx)).collect()
        });
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(uniform_list("leftovers", found.rows.len(), draw).track_scroll(&self.scroll).size_full())
            .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.scroll)))
            .into_any_element()
    }
}

fn draw_row(found: &Found, row: usize, cx: &mut Context<CleanUpPage>) -> Option<AnyElement> {
    let is_current = found.cursor == Some(row);
    Some(match found.rows.get(row)? {
        Row::Section(kind, range) => section(row, *kind, &found.entries[range.clone()], is_current, cx),
        Row::Entry(index) => entry(row, &found.entries[*index], is_current, cx),
        Row::Content(index, place) => content(row, &found.entries[*index], *place, is_current, cx)?,
    })
}

fn frame(row: usize, label: String, is_current: bool, cx: &App) -> Stateful<Div> {
    let theme = theme(cx);
    div()
        .id(("leftover", row))
        .debug_selector(move || format!("leftover-{row}"))
        .aria_label(label)
        .flex()
        .items_center()
        .w_full()
        .h(px(ROW))
        .px(px(PADDING))
        .gap(px(12.))
        .border_b_1()
        .border_color(theme.colors.line)
        .when(is_current, |line| line.border_2().px(px(PADDING - 2.)).border_color(theme.colors.focus))
}

/// A row to tick.
fn line(
    row: usize,
    label: String,
    is_ticked: Option<bool>,
    is_current: bool,
    cx: &mut Context<CleanUpPage>,
) -> Stateful<Div> {
    let hover = theme(cx).colors.hover;
    frame(row, label, is_current, cx)
        .role(Role::CheckBox)
        .aria_toggled(is_ticked.map_or(Toggled::Mixed, Into::into))
        .hover(|style| style.bg(hover))
        .on_click(cx.listener(move |page, _, window, cx| page.toggle(row, window, cx)))
        .child(tick(is_ticked, cx))
}

fn section(
    row: usize,
    kind: LeftoverKind,
    entries: &[Entry],
    is_current: bool,
    cx: &mut Context<CleanUpPage>,
) -> AnyElement {
    let theme = theme(cx);
    let (name, hint) = match kind {
        LeftoverKind::EmptyFolder => (t("cleanup.empty"), ""),
        LeftoverKind::NoVideo => (t("cleanup.no_video"), t("cleanup.no_video_hint")),
        LeftoverKind::Sample => (t("cleanup.samples"), t("cleanup.samples_hint")),
        LeftoverKind::Unwanted => (t("cleanup.unwanted"), t("cleanup.unwanted_hint")),
    };
    let picked = entries.iter().filter(|entry| entry.is_picked).count();
    let is_ticked = if picked == entries.len() { Some(true) } else { (picked == 0).then_some(false) };
    let bytes = match kind {
        LeftoverKind::EmptyFolder => String::new(),
        _ => size(entries.iter().map(|entry| entry.leftover.size).sum()),
    };
    let count = number(entries.len());
    let label = format!("{}, {count} {bytes}", tr("cleanup.all_of", &[("name", &name)]));
    line(row, label, is_ticked, is_current, cx)
        .bg(theme.colors.surface_sunken)
        .child(div().flex_none().font_weight(FontWeight::BOLD).child(name))
        .child(div().flex_none().text_color(theme.colors.text_muted).child(count))
        .child(div().flex_1().min_w_0().truncate().text_color(theme.colors.text_muted).child(hint))
        .child(div().flex_none().font_weight(FontWeight::BOLD).child(bytes))
        .into_any_element()
}

fn entry(row: usize, entry: &Entry, is_current: bool, cx: &mut Context<CleanUpPage>) -> AnyElement {
    let theme = theme(cx);
    let leftover = &entry.leftover;
    let data = LibraryData::global(cx);
    let library = data.name_of(leftover.library).to_owned();
    let root = data
        .library(leftover.library)
        .and_then(|library| library.roots.iter().find(|root| root.id == leftover.root).map(|root| root.path.clone()));
    let path = root.map_or_else(|| leftover.path.clone(), |root| root.join(&leftover.path));
    let name: SharedString = leftover.path.display().to_string().into();
    let whole: SharedString = path.display().to_string().into();
    let files = match (leftover.kind, leftover.files()) {
        (LeftoverKind::NoVideo | LeftoverKind::Sample, files) if files > 0 => {
            tr("cleanup.files", &[("n", &number(files))])
        }
        _ => String::new(),
    };
    let bytes = if leftover.kind == LeftoverKind::EmptyFolder { String::new() } else { size(leftover.size) };
    let label: Vec<&str> = [&*name, &library, &files, &bytes].into_iter().filter(|part| !part.is_empty()).collect();
    let is_open = entry.is_open;
    let fold = leftover.content().next().is_some().then(|| {
        let (icon, label) =
            if is_open { ("chevron-down", t("rename.collapse")) } else { ("chevron-right", t("rename.expand")) };
        PushButton::icon(("open-leftover", row), icon, label).spoken(format!("{label}: {name}")).on_click(cx.listener(
            move |page, _, window, cx| {
                cx.stop_propagation();
                page.open(row, !is_open, window, cx);
            },
        ))
    });
    let muted = || div().flex_none().truncate().text_color(theme.colors.text_muted);
    line(row, label.join(", "), Some(entry.is_picked), is_current, cx)
        .when(entry.is_picked, |line| line.bg(theme.colors.selected))
        .child(div().flex().flex_none().justify_center().w(px(FOLD)).children(fold))
        .child(
            div()
                .id(("leftover-path", row))
                .flex_1()
                .min_w_0()
                .truncate()
                .child(name)
                .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx)),
        )
        .child(muted().w(px(LIBRARY)).child(library))
        .child(muted().w(px(FILES)).text_right().child(files))
        .child(div().flex_none().w(px(SIZE)).text_right().child(bytes))
        .child(PushButton::icon(("reveal-leftover", row), "folder-open", t("movie.reveal")).on_click(
            move |_, window, cx| {
                cx.stop_propagation();
                reveal(&path, window, cx);
            },
        ))
        .into_any_element()
}

/// A file or folder that goes with its entry. It cannot be picked by itself.
fn content(row: usize, entry: &Entry, place: usize, is_current: bool, cx: &App) -> Option<AnyElement> {
    let theme = theme(cx);
    let (path, is_folder, bytes) = entry.leftover.content().nth(place)?;
    let name = path.display().to_string();
    let bytes = if is_folder { String::new() } else { size(bytes) };
    let label = if is_folder { name.clone() } else { format!("{name}, {bytes}") };
    let line = frame(row, label, is_current, cx)
        .role(Role::ListItem)
        .pl(px(if is_current { INDENT - 2. } else { INDENT }))
        .text_color(theme.colors.text_muted)
        .child(icon(if is_folder { "folder" } else { "file-text" }, px(14.)))
        .child(div().flex_1().min_w_0().truncate().child(name))
        .child(div().flex_none().w(px(SIZE)).text_right().child(bytes))
        .child(div().flex_none().w(px(REVEAL)));
    Some(line.into_any_element())
}
