//! The bar at the bottom: every page acts from here.

use gpui_kit::{
    AnyElement, App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, StyledText, div, px,
};

use crate::ui::theme::theme;

/// A sentence on the left, buttons on the right; the last one is the primary one.
pub fn counter(text: &str, buttons: Vec<AnyElement>, cx: &App) -> impl IntoElement + use<> {
    counter_with(counter_text(text).into_any_element(), buttons, cx)
}

/// [`counter`] with something else than a sentence on the left.
pub fn counter_with(left: AnyElement, buttons: Vec<AnyElement>, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    div()
        .id("counter")
        .debug_selector(|| "counter".into())
        .role(Role::Toolbar)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .min_h(px(60.))
        .py(px(9.))
        .px(px(20.))
        .border_t_1()
        .border_color(theme.colors.line)
        .bg(theme.colors.surface_raised)
        .child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).child(left))
        .children(buttons)
}

/// Shows the parts between `<b>` and `</b>` bold.
pub fn counter_text(text: &str) -> StyledText {
    let mut plain = String::with_capacity(text.len());
    let mut bold = Vec::new();
    for (index, part) in text.split("<b>").enumerate() {
        let (strong, rest) = if index == 0 { ("", part) } else { part.split_once("</b>").unwrap_or((part, "")) };
        let start = plain.len();
        plain.push_str(strong);
        if !strong.is_empty() {
            bold.push((start..plain.len(), FontWeight::BOLD.into()));
        }
        plain.push_str(rest);
    }
    StyledText::new(plain).with_highlights(bold)
}
