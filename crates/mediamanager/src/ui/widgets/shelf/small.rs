//! The small shelf below a list of work: what is done stands on it, what is left are holes.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Div, InteractiveElement as _, ParentElement as _, Styled as _, Window, div, px, rems};
use mm_domain::rows::ImageRef;

use super::board;
use crate::ui::images;
use crate::ui::theme::theme;
use crate::ui::widgets::Turned;

/// More would be too thin to read.
const SLOTS: usize = 40;
/// Of a longer list this many done ones stay in view.
const DONE: usize = 30;
const WIDEST: f32 = 35.;
/// Lower ones have no room for the year.
const LOW: f32 = 90.;

/// The part of `count` places that is in view when `done` of them are.
pub fn small_shelf_window(count: usize, done: usize) -> std::ops::Range<usize> {
    let first = if count > SLOTS { done.saturating_sub(DONE).min(count - SLOTS) } else { 0 };
    first..count.min(first + SLOTS)
}

/// Slots of [`small_slot`] on a board.
pub fn small_shelf(slots: Vec<Div>, height: f32, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .child(div().flex().items_end().gap(px(2.)).h(px(height)).px(px(20.)).children(slots))
        .child(board(cx))
}

/// A place with the back of a title, or a hole.
pub fn small_slot(back: Option<AnyElement>, cx: &App) -> Div {
    let gap = theme(cx).colors.gap;
    div()
        .relative()
        .flex_1()
        .min_w(px(3.))
        .max_w(px(WIDEST))
        .h_full()
        .when(back.is_none(), |slot| {
            let hole = div().size_full().border_1().border_b_0().border_dashed();
            slot.child(hole.border_color(gap).opacity(0.55))
        })
        .children(back)
}

pub fn small_spine(
    name: &str,
    year: Option<u16>,
    poster: Option<ImageRef>,
    height: f32,
    window: &Window,
    cx: &mut App,
) -> Div {
    let theme = theme(cx);
    let is_low = height < LOW;
    let (background, band, ink) = match poster.and_then(|poster| images::spine_colors(poster, window, cx)) {
        Some(colors) => (colors.background.into(), colors.band.into(), colors.ink.into()),
        None => (theme.colors.sleeve, theme.library_color("graphite"), theme.colors.on_sleeve),
    };
    let band_height = [6., 14., 26.][name.len() % 3] * if is_low { 0.6 } else { 1. };
    let foot = if is_low { 5. } else { 22. };
    let back = Turned {
        text: name.to_owned().into(),
        family: theme.font_spine.clone(),
        weight: theme.spine_weight,
        size: rems(0.6875),
        color: ink,
        length: px(height - band_height - 6. - foot),
    };
    div()
        .debug_selector(|| "done-title".into())
        .flex()
        .flex_col()
        .items_center()
        .size_full()
        .rounded_t(px(2.))
        .overflow_hidden()
        .bg(background)
        .text_color(ink)
        .child(div().w_full().h(px(band_height)).flex_none().bg(band))
        .child(div().flex_1().pt(px(6.)).child(back))
        .when(!is_low, |back| {
            let year = year.map(|year| format!("{:02}", year % 100));
            back.child(div().h(px(12.)).mb(px(6.)).text_size(px(9.)).line_height(px(12.)).children(year))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_list_moves_past_the_window() {
        assert_eq!(small_shelf_window(12, 12), 0..12);
        assert_eq!(small_shelf_window(118, 0), 0..40);
        assert_eq!(small_shelf_window(118, 50), 20..60);
        assert_eq!(small_shelf_window(118, 118), 78..118, "no empty room behind the last one");
    }
}
