//! An episode on the shelf: a file, or the hole where one should be.

use gpui_kit::base::Button;
use gpui_kit::base::motion::transition;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, Div, ElementId, FontWeight, Hsla, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, point, px,
};
use mm_domain::rows::{AttentionFlag, EpisodeRow};

use super::super::code;
use super::super::seasons::State;
use super::card::card;
use super::lines::{BLOCK_HEIGHT, BLOCK_WIDTH, width_of};
use crate::app::i18n::t;
use crate::ui::theme::{Theme, theme};
use crate::ui::widgets::controls::{icon, ring};
use crate::ui::widgets::shelf::peek;

const LIFT: f32 = 7.;
/// Numbers from here on are set smaller to fit.
const LONG_NUMBER: u32 = 1000;

#[expect(clippy::struct_excessive_bools, reason = "each stands for itself")]
pub struct Look {
    pub state: State,
    /// Background, band and text of a file: the colours of the show's spine in the library.
    pub paint: (Hsla, Hsla, Hsla),
    pub band: f32,
    /// The panel tells about it.
    pub is_chosen: bool,
    pub is_selected: bool,
    /// The keyboard is on it.
    pub is_focused: bool,
    /// Left out where the whole season was watched.
    pub shows_watched: bool,
}

/// `episodes` are all in one file. Add `on_click`.
pub fn block(
    id: impl Into<ElementId>,
    episodes: &[EpisodeRow],
    look: &Look,
    window: &mut Window,
    cx: &mut App,
) -> Button {
    let theme = theme(cx);
    let id = id.into();
    let hovered = window.use_keyed_state((id.clone(), "hover"), cx, |_, _| false);
    let is_hovered = *hovered.read(cx);
    let up = is_hovered || look.is_chosen;
    let lift = transition(
        ElementId::from((id.clone(), "lift")),
        if up { px(LIFT) } else { px(0.) },
        Theme::pull(),
        window,
        cx,
    );
    let mark = mark(episodes, look);
    let numbers = episodes.iter().map(|row| {
        let number = row.number.map(|number| number.episode);
        div()
            .w(px(BLOCK_WIDTH))
            .flex()
            .justify_center()
            .when(number.is_some_and(|number| number >= LONG_NUMBER), |cell| cell.text_size(theme.text.small))
            .child(number.map_or("?".to_owned(), |number| number.to_string()))
    });
    let body = div()
        .relative()
        .top(-lift)
        .flex()
        .flex_col()
        .size_full()
        .items_center()
        .justify_between()
        .pt(px(if look.state == State::Present { look.band + 4. } else { 8. }))
        .pb(px(6.))
        .rounded_t(px(2.))
        .font_weight(FontWeight::BOLD)
        .text_size(theme.text.lead)
        .child(div().flex().w_full().justify_around().children(numbers))
        .children(mark.map(|name| icon(name, px(14.))));
    let body = dress(body, look, &theme);
    let label = label(episodes, look);
    let is_peeking = if window.last_input_was_keyboard() { look.is_focused } else { is_hovered };
    let card = is_peeking.then(|| {
        let card = card(episodes, state_text(look), window, cx);
        peek(Anchor::BottomLeft, point(px(0.), px(-LIFT - 8.)), card, cx)
    });
    Button::new(id)
        .focusable(false)
        .selected(look.is_selected)
        .accessibility_label(label)
        .flex_none()
        .w(px(width_of(episodes.len())))
        .h(px(BLOCK_HEIGHT))
        .on_hover(move |inside, _, cx| {
            hovered.update(cx, |hovered, cx| {
                *hovered = *inside;
                cx.notify();
            });
        })
        .relative()
        .child(body)
        .children(card)
}

fn dress(body: Div, look: &Look, theme: &Theme) -> Div {
    let colors = &theme.colors;
    let body = match look.state {
        State::Present => body
            .overflow_hidden()
            .bg(look.paint.0)
            .text_color(look.paint.2)
            .child(div().absolute().left_0().right_0().top_0().h(px(look.band)).bg(look.paint.1))
            .child(div().absolute().left_0().top_0().bottom_0().w(px(1.)).bg(theme.edge_light()))
            .child(div().absolute().right_0().top_0().bottom_0().w(px(1.)).bg(theme.edge_dark())),
        State::Missing => body.border_2().border_dashed().border_color(colors.gap).text_color(colors.gap),
        State::Gone => body.border_2().border_dashed().border_color(colors.error).text_color(colors.error),
        State::Later | State::Unwanted => body
            .border_1()
            .border_color(colors.line_strong)
            .text_color(colors.text_muted)
            .font_weight(FontWeight::MEDIUM),
    };
    let rings = match (look.is_chosen, look.is_selected) {
        (true, _) => vec![ring(colors.focus, 4.), ring(colors.bg, 1.)],
        (false, true) => vec![ring(colors.accent, 3.)],
        (false, false) => Vec::new(),
    };
    body.when(!rings.is_empty(), |body| body.shadow(rings))
}

/// One icon at most, and only when there is something to say.
fn mark(episodes: &[EpisodeRow], look: &Look) -> Option<&'static str> {
    match look.state {
        _ if look.is_selected => Some("check"),
        State::Missing => Some("gap"),
        State::Gone => Some("circle-alert"),
        State::Later => Some("clock"),
        State::Unwanted => Some("ban"),
        State::Present if is_damaged(episodes) => Some("triangle-alert"),
        State::Present if episodes.iter().any(|row| row.attention.contains(&AttentionFlag::MissingNfo)) => {
            Some("file-text")
        }
        State::Present => look.shows_watched.then_some("eye"),
    }
}

fn is_damaged(episodes: &[EpisodeRow]) -> bool {
    episodes.iter().any(|row| row.attention.contains(&AttentionFlag::DamagedVideo))
}

/// "S02E05 Dry Dock, missing"
fn label(episodes: &[EpisodeRow], look: &Look) -> SharedString {
    let names = episodes.iter().map(|row| format!("{} {}", code(row.number), row.title).trim_end().to_owned());
    let mut parts: Vec<String> = names.collect();
    parts.extend(state_text(look).map(str::to_owned));
    parts.extend(is_damaged(episodes).then(|| t("gap.damaged").to_owned()));
    parts.join(", ").into()
}

fn state_text(look: &Look) -> Option<&'static str> {
    let key = match look.state {
        State::Missing => "tv.is_missing",
        State::Gone => "tv.is_gone",
        State::Later => "tv.is_later",
        State::Unwanted => "tv.is_unwanted",
        State::Present if look.shows_watched => "facet.is_watched",
        State::Present => return None,
    };
    Some(t(key))
}
