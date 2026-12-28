use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Entity, IntoElement, ParentElement as _, SharedString, Styled as _, div, px};

use crate::ui::theme::theme;

/// A text input in the look of the app.
pub fn input(state: &Entity<InputState>, cx: &App) -> Input {
    let theme = theme(cx);
    Input::new(state).h(px(32.)).bg(theme.colors.surface_sunken).border_color(theme.colors.line_strong)
}

/// A labelled control of a form, with an optional hint or problem below it.
pub fn field(
    label: impl Into<SharedString>,
    control: impl IntoElement,
    hint: Option<SharedString>,
    cx: &App,
) -> impl IntoElement {
    let theme = theme(cx);
    div()
        .flex()
        .gap(px(10.))
        .mb(px(9.))
        .child(div().w(px(116.)).flex_none().pt(px(6.)).text_color(theme.colors.text_muted).child(label.into()))
        .child(div().flex().flex_col().flex_1().min_w_0().gap(px(6.)).child(control).when_some(hint, |column, hint| {
            column.child(div().text_size(theme.text.small).text_color(theme.colors.text_muted).child(hint))
        }))
}
