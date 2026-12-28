use gpui_kit::base::{Button, Selectable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div, px,
};

use crate::app::i18n::t;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{focus_ring, icon};
use crate::ui::widgets::leader;

/// Opens the activity list. Without a running job it shows a check mark.
#[derive(IntoElement)]
pub struct JobButton {
    /// The running job.
    pub label: Option<String>,
    /// `None` also while the running job does not know how much there is to do.
    pub percent: Option<u32>,
    /// Narrow windows show the leader alone.
    pub wide: bool,
    pub open: bool,
}

impl Selectable for JobButton {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for JobButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = theme(cx);
        let mark = if self.label.is_some() {
            leader(self.percent, cx).into_any_element()
        } else {
            icon("circle-check", px(16.)).into_any_element()
        };
        Button::new("activity-button")
            .accessibility_label(self.label.clone().unwrap_or_else(|| t("activity.title").to_owned()))
            .h(px(32.))
            .px(px(5.))
            .gap(px(7.))
            .rounded(theme.radius_control)
            .text_size(theme.text.body)
            .font_weight(FontWeight::SEMIBOLD)
            .when(self.open, |button| button.bg(theme.colors.selected))
            .hover(|style| style.bg(theme.colors.hover))
            .focus_visible(|style| style.shadow(focus_ring(&theme)))
            .child(mark)
            .children(
                self.label
                    .filter(|_| self.wide)
                    .map(|label| div().max_w(px(220.)).truncate().line_height(px(18.)).child(label)),
            )
            .on_click(|_, _, _| {})
    }
}
