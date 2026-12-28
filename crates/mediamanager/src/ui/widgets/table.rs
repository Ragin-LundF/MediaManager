//! Rows and header of a table. Put the rows into a `v_virtual_list`; the columns keep their widths across all rows.

use gpui_kit::{
    App, Div, ElementId, FontWeight, InteractiveElement as _, Role, Stateful, StatefulInteractiveElement as _,
    Styled as _, div, px, relative,
};

use crate::ui::theme::theme;

pub const ROW_HEIGHT: f32 = 32.;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Column {
    /// Points.
    Fixed(f32),
    /// Smallest width in points, and the share of the room that is left.
    Flexible(f32, f32),
}

/// An empty cell of `column`.
pub fn cell(column: Column) -> Div {
    let cell = div().flex().items_center().overflow_hidden().whitespace_nowrap();
    match column {
        Column::Fixed(width) => cell.w(px(width)).flex_none(),
        Column::Flexible(min, share) => {
            let mut cell = cell.min_w(px(min)).flex_basis(relative(0.));
            cell.style().flex_grow = Some(share);
            cell
        }
    }
}

pub fn table_header(cx: &App) -> Div {
    let theme = theme(cx);
    row().bg(theme.colors.surface).font_weight(FontWeight::SEMIBOLD).border_color(theme.colors.line)
}

pub fn table_row(id: impl Into<ElementId>, selected: bool, cx: &App) -> Stateful<Div> {
    let theme = theme(cx);
    let hover = theme.colors.hover;
    let row = row().id(id).role(Role::Row).aria_selected(selected).border_color(theme.colors.line);
    if selected { row.bg(theme.colors.selected) } else { row.hover(move |style| style.bg(hover)) }
}

fn row() -> Div {
    div().flex().flex_none().w_full().items_center().h(px(ROW_HEIGHT)).px(px(20.)).gap(px(14.)).border_b_1()
}
