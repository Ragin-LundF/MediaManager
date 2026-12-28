use gpui_kit::base::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _, div, px,
};

use super::controls::icon;
use crate::ui::theme::theme;

/// One of several things in a dialog, of which one is picked: a dot, a name and what else there is to know.
pub fn pick_row(
    (id, index): (&'static str, usize),
    name: impl Into<SharedString>,
    detail: impl IntoElement,
    is_picked: bool,
    cx: &App,
) -> Button {
    let theme = theme(cx);
    let name = name.into();
    let dot = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(18.))
        .mt(px(1.))
        .rounded_full()
        .border_1()
        .border_color(if is_picked { theme.colors.accent } else { theme.colors.line_strong })
        .when(is_picked, |dot| {
            dot.bg(theme.colors.accent).text_color(theme.colors.on_accent).child(icon("check", px(12.)))
        });
    let words = div()
        .flex_1()
        .min_w_0()
        .text_left()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(name.clone()))
        .child(detail);
    Button::new((id, index))
        .debug_selector(|| format!("{id}-{index}"))
        .accessibility_label(name)
        .selected(is_picked)
        .w_full()
        .items_start()
        .justify_start()
        .gap(px(12.))
        .p(px(12.))
        .border_t_1()
        .border_color(theme.colors.line)
        .when(is_picked, |row| row.bg(theme.colors.selected))
        .when(!is_picked, |row| row.hover(|style| style.bg(theme.colors.hover)))
        .focus_visible(|style| style.border_color(theme.colors.focus))
        .child(dot)
        .child(words)
}
