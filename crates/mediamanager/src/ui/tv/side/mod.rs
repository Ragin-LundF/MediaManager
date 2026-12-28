//! The panel at the side: the show, a season or an episode, without leaving the page.

mod episode;
mod hole;
mod season;
mod show;

use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
};

pub use show::status_text;

use super::page::{ShowPage, Shown, Subject};
use crate::ui::theme::theme;

const PADDING: f32 = 24.;
const PADDING_NARROW: f32 = 16.;

pub fn side_width(is_wide: bool) -> f32 {
    if is_wide { 320. } else { 270. }
}

/// Between the edges of the panel.
fn inner_width(is_wide: bool) -> f32 {
    side_width(is_wide) - 2. * padding(is_wide)
}

fn padding(is_wide: bool) -> f32 {
    if is_wide { PADDING } else { PADDING_NARROW }
}

impl ShowPage {
    pub(super) fn side(
        &self,
        shown: &Shown,
        is_wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let content: AnyElement = match self.subject {
            Subject::Show => self.about_show(is_wide, window, cx),
            Subject::Season(number) => self.about_season(shown, number, window, cx),
            Subject::Episode(id) => self.about_episode(shown, id, is_wide, window, cx),
        };
        div()
            .debug_selector(|| "side".into())
            .relative()
            .flex_none()
            .w(px(side_width(is_wide)))
            .h_full()
            .bg(theme.colors.surface)
            .border_l_1()
            .border_color(theme.colors.line)
            .child(
                div()
                    .id("side")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.side_scroll)
                    .px(px(padding(is_wide)))
                    .pb(px(28.))
                    .child(content),
            )
            .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.side_scroll)))
    }
}

/// The name of what the panel tells about.
fn title(text: &str, cx: &App) -> Div {
    let theme = theme(cx);
    div()
        .debug_selector(|| "side-title".into())
        .font_family(theme.font_title.clone())
        .font_weight(theme.title_weight)
        .text_size(theme.text.h2 * theme.title_scale)
        .line_height(relative(1.15))
        .child(theme.title_case(text))
}

fn heading(text: &str, cx: &App) -> Div {
    let theme = theme(cx);
    div()
        .mt(px(22.))
        .mb(px(8.))
        .font_family(theme.font_title.clone())
        .font_weight(theme.title_weight)
        .text_size(theme.text.h3 * theme.title_scale)
        .line_height(relative(1.2))
        .child(theme.title_case(text))
}

fn paragraph(text: impl Into<gpui_kit::SharedString>) -> Div {
    div().line_height(relative(1.5)).child(text.into())
}

fn buttons() -> Div {
    div().flex().flex_wrap().items_center().gap(px(8.)).mt(px(16.))
}
