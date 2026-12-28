//! The opened case: back cover, spine and front.

use gpui_kit::{
    Animation, AnimationExt as _, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    SharedString, Styled as _, Window, div, px, relative, rems,
};

use super::page::{MoviePage, Shown};
use crate::app::title::Gap;
use crate::ui::images;
use crate::ui::theme::{Theme, theme};
use crate::ui::widgets::Turned;
use crate::ui::widgets::shelf::poster_or_sleeve;

const MOST_WIDTH: f32 = 1320.;
const SPINE_WIDTH: f32 = 46.;
const BAND_HEIGHT: f32 = 44.;
/// What stands above and below the case in the window.
const AROUND: f32 = 290.;

impl MoviePage {
    pub(super) fn case(
        &self,
        shown: &Shown,
        is_wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme(cx);
        let height = (window.viewport_size().height - px(AROUND)).clamp(px(500.), px(640.));
        let color = super::library_color(shown.library, cx);
        let front = poster_or_sleeve(&shown.title, color, height * (2. / 3.), window, cx).rounded_l(px(0.));
        let back = div()
            .size_full()
            .flex()
            .flex_col()
            .p(px(if is_wide { 34. } else { 18. }))
            .bg(theme.colors.surface_raised)
            .child(self.back(shown, is_wide, window, cx));
        // The case opens: its back comes out of the spine.
        let back = if cx.reduce_motion() {
            back.into_any_element()
        } else {
            let id = SharedString::from(format!("open-{}", self.id.0));
            back.relative()
                .with_animation(
                    id,
                    Animation::new(Theme::open_time()).with_easing(gpui_kit::ease_out_quint()),
                    |back, done| back.left(relative(1. - done)).opacity(done),
                )
                .into_any_element()
        };
        div()
            .debug_selector(|| "case".into())
            .flex()
            .w_full()
            .max_w(px(MOST_WIDTH))
            .mx_auto()
            .h(height)
            .rounded(theme.radius_case)
            .shadow(theme.shadow_case.clone())
            .child(div().flex_1().min_w_0().h_full().overflow_hidden().rounded_l(theme.radius_case).child(back))
            .child(spine(shown, height, window, cx))
            .child(front)
    }
}

fn spine(shown: &Shown, height: Pixels, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let title = &shown.title;
    let colors = title.spine.or_else(|| images::spine_colors(title.poster()?, window, cx));
    let is_unknown = title.has(Gap::Match) && title.poster().is_none();
    let (background, band, ink) = match colors {
        Some(colors) if !is_unknown => (colors.background.into(), colors.band.into(), colors.ink.into()),
        _ => (theme.colors.sleeve, theme.library_color("graphite"), theme.colors.on_sleeve),
    };
    let name = Turned {
        text: title.name().to_owned().into(),
        family: theme.font_spine.clone(),
        weight: theme.spine_weight,
        size: rems(1.125),
        color: ink,
        length: height - px(BAND_HEIGHT + 12. + 40.),
    };
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .w(px(SPINE_WIDTH))
        .h_full()
        .bg(background)
        .text_color(ink)
        .child(div().w_full().h(px(BAND_HEIGHT)).flex_none().bg(band))
        .child(div().absolute().left_0().top_0().bottom_0().w(px(1.)).bg(theme.edge_dark()))
        .child(div().absolute().right_0().top_0().bottom_0().w(px(1.)).bg(theme.edge_dark()))
        .child(div().flex_1().pt(px(12.)).child(name))
        .child(div().pb(px(12.)).text_size(theme.text.micro).children(title.year().map(|year| year.to_string())))
}
