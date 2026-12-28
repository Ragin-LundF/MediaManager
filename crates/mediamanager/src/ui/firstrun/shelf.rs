//! The shelf below the steps: it gets fuller with each of them.

use gpui_kit::{App, IntoElement, ParentElement as _, Styled as _, div, px};

use super::WIDTH;
use crate::ui::theme::theme;

const HEIGHT: f32 = 108.;
/// Spines that come with each step.
const PER_STEP: usize = 9;
/// Width, band and colour of the spines; they repeat.
const SPINES: [(f32, f32, &str); 12] = [
    (24., 14., "red"),
    (20., 6., "graphite"),
    (28., 26., "teal"),
    (22., 6., "orange"),
    (32., 14., "blue"),
    (20., 14., "pink"),
    (25., 6., "green"),
    (21., 26., "violet"),
    (30., 6., "graphite"),
    (22., 14., "teal"),
    (26., 14., "red"),
    (20., 6., "blue"),
];

/// Only a picture: nobody needs to hear about it.
pub fn spines(step: usize, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let spines = SPINES.into_iter().cycle().take(PER_STEP * (step + 1)).map(|(width, band, color)| {
        div()
            .flex_none()
            .w(px(width))
            .h(px(HEIGHT))
            .rounded_t(px(2.))
            .bg(theme.library_color(color))
            .border_l_1()
            .border_color(theme.edge_light())
            .child(div().mt(px(10.)).h(px(band)).w_full().bg(theme.on_library().opacity(0.35)))
    });
    let spines: Vec<_> = spines.collect();
    div().flex().items_end().gap(px(1.)).w_full().max_w(px(WIDTH)).h(px(HEIGHT)).overflow_hidden().children(spines)
}
