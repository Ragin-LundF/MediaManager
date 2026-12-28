use std::f32::consts::TAU;

use gpui_kit::{App, FontWeight, IntoElement, ParentElement as _, PathBuilder, Styled as _, canvas, div, point, px};

use crate::ui::theme::theme;

/// The film leader: a pie that fills from the top, with the percentage in the middle.
#[expect(clippy::cast_precision_loss, reason = "percent")]
pub fn leader(percent: u32, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let accent = theme.colors.accent;
    let share = percent.min(100) as f32 / 100.;
    let pie = canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            if share <= 0. {
                return;
            }
            let (center, radius) = (bounds.center(), bounds.size.width / 2.);
            // A full circle has no direction; stop just before it.
            let angle = share.min(0.9999) * TAU;
            let mut path = PathBuilder::fill();
            path.move_to(center);
            path.line_to(center - point(px(0.), radius));
            path.arc_to(
                point(radius, radius),
                px(0.),
                share > 0.5,
                true,
                center + point(radius * angle.sin(), -radius * angle.cos()),
            );
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, accent);
            }
        },
    )
    .absolute()
    .inset_0();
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
                .child(percent.to_string()),
        )
}
