use gpui_kit::{App, IntoElement, ParentElement as _, SharedString, Styled as _, div, px};

use super::controls::PushButton;
use crate::app::actions::Back;

/// The way back at the top of every page below a library. `label` says where it leads.
pub fn crumb(label: impl Into<SharedString>) -> impl IntoElement {
    div().flex().flex_none().items_center().gap(px(6.)).h(px(48.)).px(px(16.)).child(
        PushButton::new("back", label)
            .quiet()
            .with_icon("chevron-left")
            .on_click(|_, window, cx: &mut App| window.dispatch_action(Box::new(Back), cx)),
    )
}
