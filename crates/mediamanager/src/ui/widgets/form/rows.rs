use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Subscription, Window, div, px, relative,
};

use super::list::Changed;
use super::reveal::Reveal;
use super::{Column, RowDown, RowUp};
use crate::app::i18n::{t, tr};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, input};

/// Rows shown at first: a long cast would push all other fields away.
const FIRST_ROWS: usize = 8;

/// A table of texts. Enter adds a row below, Alt with up or down moves one.
pub struct RowsEditor {
    columns: &'static [Column],
    rows: Vec<Row>,
    shows_all: bool,
    reveal: Reveal,
    next_id: usize,
}

struct Row {
    id: usize,
    cells: Vec<Entity<InputState>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Changed> for RowsEditor {}

impl RowsEditor {
    pub fn new(
        columns: &'static [Column],
        values: Vec<Vec<String>>,
        reveal: Reveal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut editor = Self { columns, rows: Vec::new(), shows_all: values.len() <= FIRST_ROWS, reveal, next_id: 0 };
        for values in values {
            let row = editor.row(&values, window, cx);
            editor.rows.push(row);
        }
        editor
    }

    /// Without empty rows.
    pub fn values(&self, cx: &App) -> Vec<Vec<String>> {
        let text = |cell: &Entity<InputState>| cell.read(cx).value().trim().to_owned();
        let rows = self.rows.iter().map(|row| row.cells.iter().map(text).collect::<Vec<String>>());
        rows.filter(|row| row.iter().any(|text| !text.is_empty())).collect()
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.first() {
            row.cells[0].update(cx, |cell, cx| cell.focus(window, cx));
        }
    }

    fn row(&mut self, values: &[String], window: &mut Window, cx: &mut Context<Self>) -> Row {
        let id = self.next_id;
        self.next_id += 1;
        let cells: Vec<_> = (0..self.columns.len())
            .map(|column| {
                let text = values.get(column).cloned().unwrap_or_default();
                cx.new(|cx| InputState::new(window, cx).default_value(text))
            })
            .collect();
        let subscriptions = cells
            .iter()
            .map(|cell| {
                cx.subscribe_in(cell, window, move |editor, _, event, window, cx| match event {
                    InputEvent::Change => cx.emit(Changed),
                    InputEvent::PressEnter { .. } => {
                        let below = editor.rows.iter().position(|row| row.id == id).map_or(0, |index| index + 1);
                        editor.add(below, window, cx);
                    }
                    InputEvent::Focus | InputEvent::Blur => {}
                })
            })
            .collect();
        Row { id, cells, _subscriptions: subscriptions }
    }

    fn add(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.shows_all |= index >= FIRST_ROWS;
        let row = self.row(&[], window, cx);
        row.cells[0].update(cx, |cell, cx| cell.focus(window, cx));
        self.rows.insert(index, row);
        cx.notify();
    }

    fn remove(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.rows.iter().position(|row| row.id == id) else { return };
        self.rows.remove(index);
        if let Some(row) = self.rows.get(index).or(self.rows.last()) {
            row.cells[0].update(cx, |cell, cx| cell.focus(window, cx));
        }
        cx.emit(Changed);
        cx.notify();
    }

    fn shift(&mut self, up: bool, window: &Window, cx: &mut Context<Self>) {
        let has_focus = |row: &Row| row.cells.iter().any(|cell| cell.focus_handle(cx).is_focused(window));
        let Some(from) = self.rows.iter().position(has_focus) else { return };
        let to = if up { from.checked_sub(1) } else { Some(from + 1).filter(|to| *to < self.rows.len()) };
        if let Some(to) = to {
            self.rows.swap(from, to);
            self.shows_all |= to >= FIRST_ROWS;
            cx.emit(Changed);
            cx.notify();
        }
    }
}

impl Render for RowsEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let total: u8 = self.columns.iter().map(|column| column.share).sum();
        let share = |column: &Column| relative(f32::from(column.share) / f32::from(total));
        let header = div().flex().gap(px(6.)).pr(px(38.)).children(self.columns.iter().map(|column| {
            div()
                .flex_basis(share(column))
                .min_w_0()
                .text_size(theme.text.small)
                .text_color(theme.colors.text_muted)
                .child(t(column.label))
        }));
        let shown = if self.shows_all { self.rows.len() } else { FIRST_ROWS };
        let rows: Vec<_> = self
            .rows
            .iter()
            .take(shown)
            .map(|row| {
                let id = row.id;
                let cells = row.cells.iter().zip(self.columns).map(|(cell, column)| {
                    div()
                        .relative()
                        .flex_basis(share(column))
                        .min_w_0()
                        .child(input(cell, cx).aria_label(t(column.label)))
                        .child(self.reveal.watch(cell.focus_handle(cx)))
                });
                div().flex().gap(px(6.)).children(cells).child(
                    PushButton::icon(("remove", id), "x", t("form.remove_row"))
                        .on_click(cx.listener(move |editor, _, window, cx| editor.remove(id, window, cx))),
                )
            })
            .collect();
        let hidden = self.rows.len().saturating_sub(shown);
        div()
            .key_context("FormRows")
            .on_action(cx.listener(|editor, _: &RowUp, window, cx| editor.shift(true, window, cx)))
            .on_action(cx.listener(|editor, _: &RowDown, window, cx| editor.shift(false, window, cx)))
            .flex()
            .flex_col()
            .gap(px(6.))
            .when(!rows.is_empty(), |column| column.child(header))
            .children(rows)
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(
                        PushButton::new("add", t("form.add"))
                            .quiet()
                            .with_icon("plus")
                            .on_click(cx.listener(|editor, _, window, cx| editor.add(editor.rows.len(), window, cx))),
                    )
                    .when(hidden > 0, |bar| {
                        bar.child(PushButton::new("all", tr("form.show_more", &[("n", &hidden)])).quiet().on_click(
                            cx.listener(|editor, _, _, cx| {
                                editor.shows_all = true;
                                cx.notify();
                            }),
                        ))
                    }),
            )
    }
}
