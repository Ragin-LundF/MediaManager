use gpui_kit::base::Button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::icon;
use crate::ui::theme::theme;

type OnChoose = Box<dyn Fn(&mut Window, &mut App)>;

/// One of a few choices that exclude each other.
pub struct Segment {
    pub(super) label: SharedString,
    icon: Option<&'static str>,
    pub(super) selected: bool,
    pub(super) on_choose: OnChoose,
}

impl Segment {
    pub fn new(
        label: impl Into<SharedString>,
        selected: bool,
        on_choose: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self { label: label.into(), icon: None, selected, on_choose: Box::new(on_choose) }
    }

    /// Shows the icon instead of the label, which becomes the tooltip.
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }
}

pub fn segments(id: &'static str, label: &'static str, choices: Vec<Segment>, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let colors = theme.colors.clone();
    let radius = theme.radius_control - px(1.);
    let last = choices.len() - 1;
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(label)
        .flex()
        .flex_none()
        .border_1()
        .border_color(colors.line_strong)
        .rounded(theme.radius_control)
        .bg(colors.surface)
        .children(choices.into_iter().enumerate().map(|(index, choice)| {
            let Segment { label, icon: name, selected, on_choose } = choice;
            Button::new(ElementId::from((id, index)))
                .debug_selector(|| format!("{id}-{index}"))
                .accessibility_label(label.clone())
                .selected(selected)
                .h(px(30.))
                .px(px(11.))
                .text_size(theme.text.body)
                .font_weight(FontWeight::MEDIUM)
                .when(index > 0, |button| button.border_l_1().border_color(colors.line))
                .when(index == 0, |button| button.rounded_l(radius))
                .when(index == last, |button| button.rounded_r(radius))
                .when(selected, |button| button.bg(colors.text).text_color(colors.surface_raised))
                .when(!selected, |button| button.hover(|style| style.bg(colors.hover)))
                .focus_visible(|style| style.border_2().border_color(colors.focus))
                .map(|button| match name {
                    Some(name) => button
                        .child(icon(name, px(16.)))
                        .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx)),
                    None => button.child(label),
                })
                .on_click(move |_, window, cx| on_choose(window, cx))
        }))
}
