use gpui_kit::{
    Anchor, App, Div, IntoElement, ParentElement as _, Pixels, Point, Styled as _, anchored, deferred, div, px,
};

use crate::ui::theme::theme;

/// What comes up beside a spine while the mouse or the keyboard is on it. It floats above the page and stays inside the
/// window. `anchor` is the corner of `front` that lies `offset` away from the top left of the parent.
pub fn peek(anchor: Anchor, offset: Point<Pixels>, front: Div, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let front = div().rounded(theme.radius_case).shadow(theme.shadow_pop.clone()).child(front);
    let floating = anchored().anchor(anchor).offset(offset).snap_to_window_with_margin(px(20.)).child(front);
    div().absolute().top_0().left_0().child(deferred(floating))
}
