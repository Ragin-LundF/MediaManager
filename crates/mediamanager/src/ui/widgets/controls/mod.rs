//! Buttons, labels and fields.

mod button;
mod field;
mod focus_area;
mod gap_label;
mod icon;
mod segments;
mod select;
mod shape;
mod toggle;

pub use button::PushButton;
pub use field::{field, input};
pub use focus_area::FocusArea;
pub use gap_label::gap_label;
pub use icon::icon;
pub use segments::{Segment, segments};
pub use select::select;
pub use shape::{paint_polygon, shape_background};
pub use toggle::toggle;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, BoxShadow, Div, FocusHandle, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    SharedString, Styled as _, Window, div, point, px,
};

use crate::ui::theme::{Theme, theme};

/// Room for controls that show only while the mouse is over `group` or something inside of `focus` has the keyboard. The
/// row around them needs `group(group)` and `track_focus(focus)`. They keep their place and their labels.
pub fn on_demand(group: SharedString, focus: &FocusHandle, window: &Window, cx: &App) -> Div {
    let is_shown = focus.contains_focused(window, cx);
    div().when(!is_shown, |controls| controls.opacity(0.).group_hover(group, |style| style.opacity(1.)))
}

/// A key as it is printed on the keyboard, in the colour of the text around it.
#[derive(IntoElement)]
pub struct KeyHint(pub SharedString);

impl RenderOnce for KeyHint {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = theme(cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .min_w(px(19.))
            .h(px(19.))
            .px(px(5.))
            .border_1()
            .border_color(window.text_style().color)
            .rounded(theme.radius_control.min(px(4.)))
            .opacity(0.78)
            .text_size(theme.text.micro)
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .child(self.0)
    }
}

/// A ring of this width around something.
pub fn ring(color: Hsla, width: f32) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(width), inset: false }
}

/// The focus ring around a control: 2 pt wide, 2 pt away.
pub fn focus_ring(theme: &Theme) -> Vec<BoxShadow> {
    vec![ring(theme.colors.focus, 4.), ring(theme.colors.surface, 2.)]
}
