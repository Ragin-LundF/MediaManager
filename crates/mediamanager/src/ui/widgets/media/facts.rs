use gpui_kit::base::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
};

use crate::ui::theme::theme;

pub type OnClick = Box<dyn Fn(&mut Window, &mut App)>;

/// A name and what belongs to it: "Director", "Ridley Scott".
pub struct Fact {
    name: SharedString,
    text: Vec<(SharedString, Option<OnClick>)>,
}

impl Fact {
    pub fn new(name: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self { name: name.into(), text: vec![(text.into(), None)] }
    }

    /// Without its first part, for [`Self::link`].
    pub fn links(name: impl Into<SharedString>) -> Self {
        Self { name: name.into(), text: Vec::new() }
    }

    pub fn link(mut self, text: impl Into<SharedString>, on_click: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.text.push((text.into(), Some(Box::new(on_click))));
        self
    }

    pub fn text(mut self, text: impl Into<SharedString>) -> Self {
        self.text.push((text.into(), None));
        self
    }
}

/// Facts below each other, the names in a column of their own.
pub fn facts(id: &'static str, name_width: f32, facts: Vec<Fact>, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    div().flex().flex_col().gap(px(5.)).children(facts.into_iter().enumerate().map(|(row, fact)| {
        let parts = fact.text.into_iter().enumerate().map(|(index, (text, on_click))| match on_click {
            None => div().min_w_0().max_w_full().child(text).into_any_element(),
            Some(on_click) => {
                link(ElementId::from((SharedString::from(format!("{id}-{row}")), index)), &text, on_click, cx)
            }
        });
        div()
            .flex()
            .gap(px(16.))
            .line_height(relative(1.4))
            .child(div().w(px(name_width)).flex_none().text_color(theme.colors.text_muted).child(fact.name))
            .child(div().flex().flex_wrap().flex_1().min_w_0().gap_x(px(12.)).gap_y(px(3.)).children(parts))
    }))
}

/// Underlined words that lead somewhere.
pub fn link(id: ElementId, text: &SharedString, on_click: OnClick, cx: &App) -> AnyElement {
    let theme = theme(cx);
    Button::new(id)
        .accessibility_label(text.clone())
        .min_w_0()
        .text_size(theme.text.body)
        .text_color(theme.colors.accent_ink)
        .underline()
        .max_w_full()
        .rounded(px(2.))
        .map(|button| button.hover(|style| style.text_color(theme.colors.text)))
        .focus_visible(|style| style.bg(theme.colors.selected))
        // A path has no spaces; it may break after a slash.
        .child(div().min_w_0().text_left().line_height(relative(1.4)).child(text.replace('/', "/\u{200b}")))
        .on_click(move |_, window, cx| on_click(window, cx))
        .into_any_element()
}
