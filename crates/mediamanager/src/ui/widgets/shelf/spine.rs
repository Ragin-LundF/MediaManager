use gpui_kit::base::Button;
use gpui_kit::base::motion::transition;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, ElementId, Hsla, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, anchored, deferred, div, point, px, rems,
};

use super::cover::Standing;
use super::{gap_icon, gap_text, poster_or_sleeve};
use crate::app::title::{Gap, Title, TitleRow};
use crate::ui::images;
use crate::ui::theme::{Theme, theme};
use crate::ui::widgets::Turned;
use crate::ui::widgets::controls::icon;

pub const SPINE_HEIGHT: f32 = 192.;
/// Room above the spines of a row, so that a hovered one can rise.
pub const SPINE_TOP: f32 = 12.;
const LIFT: f32 = 9.;
const PEEK_WIDTH: f32 = 148.;

/// Longer films and shows with more seasons are thicker.
#[expect(clippy::cast_precision_loss, reason = "minutes and seasons")]
pub fn spine_width(title: &Title) -> f32 {
    let (minutes, seasons) = match &title.row {
        TitleRow::Movie(row) => (row.runtime_minutes.unwrap_or(100), 0),
        TitleRow::Show(row) => (74, row.season_count),
    };
    let body = 20. + (minutes.clamp(50, 260) as f32 - 74.) / 9.;
    (body + seasons.min(12) as f32 * 4.).round()
}

/// The back of a case. It rises under the mouse and shows its front. Add `on_click`.
pub fn spine(
    id: impl Into<ElementId>,
    title: &Title,
    library: Hsla,
    Standing { selected, focused }: Standing,
    window: &mut Window,
    cx: &mut App,
) -> Button {
    let theme = theme(cx);
    let id = id.into();
    let width = px(spine_width(title));
    let hovered = window.use_keyed_state((id.clone(), "hover"), cx, |_, _| false);
    let is_hovered = *hovered.read(cx);
    let up = is_hovered || focused;
    let lift = transition(
        ElementId::from((id.clone(), "lift")),
        if up { px(LIFT) } else { px(0.) },
        Theme::pull(),
        window,
        cx,
    );

    let unknown = title.has(Gap::Match) && title.poster().is_none();
    let colors = title.spine.or_else(|| images::spine_colors(title.poster()?, window, cx));
    let (background, band, ink) = match colors {
        Some(colors) if !unknown => (colors.background.into(), colors.band.into(), colors.ink.into()),
        _ => (theme.colors.sleeve, theme.library_color("graphite"), theme.colors.on_sleeve),
    };
    let band_height = [6., 14., 26.][title.name().len() % 3];
    let text: SharedString = if unknown { title.file_name.clone() } else { title.name().to_owned().into() };
    let gap = title.first_gap();
    let below = if gap.is_some() { 44. } else { 25. };
    let name = Turned {
        text,
        family: theme.font_spine.clone(),
        weight: theme.spine_weight,
        size: rems(0.8125),
        color: ink,
        length: px(SPINE_HEIGHT - band_height - 7. - below),
    };
    let label = match gap {
        Some(gap) => format!("{}, {}", title.name(), gap_text(gap)),
        None => title.name().to_owned(),
    };
    let back = div()
        .relative()
        .top(-lift)
        .flex()
        .flex_col()
        .items_center()
        .w(width)
        .h(px(SPINE_HEIGHT))
        .rounded_t(px(2.))
        .overflow_hidden()
        .bg(background)
        .text_color(ink)
        .child(div().w_full().h(px(band_height)).flex_none().bg(band))
        .child(div().absolute().left_0().top_0().bottom_0().w(px(1.)).bg(theme.edge_light()))
        .child(div().absolute().right_0().top_0().bottom_0().w(px(1.)).bg(theme.edge_dark()))
        .child(div().flex_1().pt(px(7.)).child(name))
        .children(gap.map(|gap| div().pb(px(7.)).child(icon(gap_icon(gap), px(12.)))))
        .child(
            div()
                .h(px(12.))
                .mb(px(6.))
                .text_size(px(9.))
                .line_height(px(12.))
                .children((!unknown).then(|| title.year()).flatten().map(|year| format!("{:02}", year % 100))),
        )
        .when(focused || selected, |back| {
            let color = if focused { theme.colors.focus } else { theme.colors.accent };
            back.child(div().absolute().inset_0().rounded_t(px(2.)).border(px(3.)).border_color(color))
        });
    let peek = is_hovered.then(|| {
        let front = poster_or_sleeve(title, library, px(PEEK_WIDTH), window, cx);
        deferred(
            anchored()
                .anchor(Anchor::TopLeft)
                .offset(point(width + px(8.), px(-10.)))
                .snap_to_window_with_margin(px(20.))
                .child(div().rounded(theme.radius_case).shadow(theme.shadow_pop.clone()).child(front)),
        )
    });
    Button::new(id)
        .focusable(false)
        .selected(selected)
        .accessibility_label(label)
        .relative()
        .flex_none()
        .w(width)
        .h(px(SPINE_HEIGHT))
        .on_hover(move |inside, _, cx| {
            hovered.update(cx, |hovered, cx| {
                *hovered = *inside;
                cx.notify();
            });
        })
        .child(back)
        .children(peek.map(|peek| div().absolute().top_0().left_0().child(peek)))
}
