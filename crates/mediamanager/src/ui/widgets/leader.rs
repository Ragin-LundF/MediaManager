use std::f32::consts::TAU;
use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, App, FontWeight, Hsla, IntoElement, ParentElement as _, PathBuilder, Styled as _,
    canvas, div, point, px,
};

use crate::ui::theme::theme;

/// The film leader: a pie that fills from the top, with the percentage in the middle. `None` while nobody knows how much
/// there is to do: then a piece of it goes round.
#[expect(clippy::cast_precision_loss, reason = "percent")]
pub fn leader(percent: Option<u32>, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let accent = theme.colors.accent;
    let pie = match percent {
        Some(percent) => pie(0., percent.min(100) as f32 / 100., accent).into_any_element(),
        None if cx.reduce_motion() => pie(0., 0.25, accent).into_any_element(),
        None => {
            let turn = Animation::new(Duration::from_millis(1500)).repeat_synced().with_max_fps(30.);
            let around = div().absolute().inset_0();
            around
                .with_animation("leader", turn, move |around, start| around.child(pie(start, 0.25, accent)))
                .into_any_element()
        }
    };
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded_full()
        .border(px(1.5))
        .border_color(theme.colors.text)
        .child(pie)
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .size(px(20.))
                .rounded_full()
                .bg(theme.colors.surface)
                .text_size(px(10.))
                .line_height(px(10.))
                .font_weight(FontWeight::BOLD)
                .children(percent.map(|percent| percent.to_string())),
        )
}

/// A piece of the circle, clockwise from the top. Both are shares of the whole.
fn pie(start: f32, share: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            if share <= 0. {
                return;
            }
            let (center, radius) = (bounds.center(), bounds.size.width / 2.);
            let at = |turn: f32| center + point(radius * (turn * TAU).sin(), -radius * (turn * TAU).cos());
            let mut path = PathBuilder::fill();
            path.move_to(center);
            path.line_to(at(start));
            // A full circle has no direction; stop just before it.
            path.arc_to(point(radius, radius), px(0.), share > 0.5, true, at(start + share.min(0.9999)));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .inset_0()
}
