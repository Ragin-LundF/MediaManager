use gpui_kit::base::Button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, FontWeight, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, div, px, transparent_black,
};

use super::{icon, shape_background};
use crate::app::i18n::number;
use crate::ui::theme::{Theme, theme};

/// A label on the edge of the shelf: how many titles lack something. Nothing left shows a check mark.
/// `compact` is for narrow windows. An `image` stands for the text where even that is too long. Add `on_click`.
pub fn gap_label(
    id: impl Into<ElementId>,
    count: usize,
    text: &'static str,
    image: Option<&'static str>,
    active: bool,
    compact: bool,
    cx: &App,
) -> Button {
    let theme = theme(cx);
    let colors = &theme.colors;
    let (color, hover) = if active {
        (colors.accent, Theme::hovered(colors.accent, colors.on_accent))
    } else {
        (transparent_black(), colors.hover)
    };
    Button::new(id)
        .accessibility_label(SharedString::from(format!("{} {text}", number(count))))
        .selected(active)
        .relative()
        .flex_none()
        .h(px(40.))
        .px(px(if compact { 5. } else { 10. }))
        .gap(px(if compact { 5. } else { 8. }))
        .rounded(theme.radius_control)
        .border_2()
        .border_color(transparent_black())
        .text_size(if compact { theme.text.small } else { theme.text.body })
        .text_color(match (active, count) {
            (true, _) => colors.on_accent,
            (false, 0) => colors.text_muted,
            (false, _) => colors.text,
        })
        .font_weight(FontWeight::MEDIUM)
        .hover(Styled::cursor_default)
        .focus_visible(|style| style.border_color(colors.focus))
        .child(shape_background(color, hover, cx))
        .map(|button| {
            if count == 0 {
                button.child(icon("check", px(16.)))
            } else {
                let size = if compact { theme.text.body } else { theme.text.lead };
                button.child(div().text_size(size).font_weight(FontWeight::BOLD).child(number(count)))
            }
        })
        .map(|button| match image {
            Some(image) => {
                button.tooltip(move |window, cx| Tooltip::new(text).build(window, cx)).child(icon(image, px(16.)))
            }
            None => button.child(text),
        })
}
