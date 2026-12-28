use gpui_kit::base::Button;
use gpui_kit::base::motion::transition;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, ElementId, FontWeight, Hsla, ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, img, px, relative,
};

use mm_domain::rows::ImageRef;

use super::gap_text;
use crate::app::title::{Gap, Title};
use crate::ui::images;
use crate::ui::theme::{Theme, theme};
use crate::ui::widgets::controls::{focus_ring, icon, ring};

/// How far a hovered cover rises.
const LIFT: f32 = 6.;

/// A title's front, 2:3: its poster, or a blank sleeve that says what is missing. Without motion or states.
pub fn poster_or_sleeve(title: &Title, library: Hsla, width: Pixels, window: &Window, cx: &mut App) -> Div {
    let theme = theme(cx);
    let case = div()
        .relative()
        .flex_none()
        .w(width)
        .h(width * 1.5)
        .rounded(theme.radius_case)
        .overflow_hidden()
        .bg(theme.colors.sleeve);
    if title.has(Gap::Match) && title.poster().is_none() {
        return case.child(unknown_sleeve(&title.file_name, library, width, &theme));
    }
    match title.poster() {
        None => case.child(
            blank_sleeve(title.name(), title.year(), width, &theme).child(sleeve_foot("image", gap_text(Gap::Poster))),
        ),
        Some(image) => case.children(
            images::cover(image, width, window, cx).map(|picture| img(picture).size_full().rounded(theme.radius_case)),
        ),
    }
}

/// The front of something that is not in the library: its poster, or its name on a blank sleeve.
pub fn poster_or_name(
    poster: Option<ImageRef>,
    name: &str,
    year: Option<u16>,
    width: Pixels,
    window: &Window,
    cx: &mut App,
) -> Div {
    let theme = theme(cx);
    let case = div()
        .relative()
        .flex_none()
        .w(width)
        .h(width * 1.5)
        .rounded(theme.radius_case)
        .overflow_hidden()
        .bg(theme.colors.sleeve);
    match poster {
        None => case.child(blank_sleeve(name, year, width, &theme)),
        Some(image) => case.children(
            images::cover(image, width, window, cx).map(|picture| img(picture).size_full().rounded(theme.radius_case)),
        ),
    }
}

/// The sleeve of a file nobody recognised: a sticker with its name.
fn unknown_sleeve(file_name: &SharedString, library: Hsla, width: Pixels, theme: &Theme) -> Div {
    let paper = theme.on_library();
    let label = div()
        .mt(width * 0.13)
        .border_1()
        .border_color(theme.edge_dark())
        .bg(paper)
        .text_color(theme.sticker_ink())
        .child(div().h(width * 0.045).w_full().bg(library))
        .child(
            div()
                .px(width * 0.05)
                .pt(width * 0.045)
                .pb(width * 0.06)
                .font_weight(FontWeight::MEDIUM)
                .line_height(relative(1.3))
                .child(breakable(file_name)),
        );
    sleeve(width, theme).child(label).child(sleeve_foot("sleeve", gap_text(Gap::Match)))
}

/// The sleeve of a known title without a poster.
fn blank_sleeve(name: &str, year: Option<u16>, width: Pixels, theme: &Theme) -> Div {
    let longest = name.split_whitespace().map(|word| word.chars().count()).max().unwrap_or_default();
    // So that a long word fits on its line and is not broken anywhere.
    let size = (0.82 / (0.58 * f32::from(u8::try_from(longest + 1).unwrap_or(u8::MAX)))).clamp(0.08, 0.15);
    sleeve(width, theme)
        .child(
            div()
                .mt(width * 0.05)
                .font_family(theme.font_title.clone())
                .font_weight(theme.title_weight)
                .text_size(width * size * theme.title_scale)
                .line_height(relative(1.08))
                .child(theme.title_case(name)),
        )
        .child(div().my(width * 0.06).w(relative(0.32)).h(px(3.)).flex_none().bg(theme.colors.on_sleeve))
        .children(year.map(|year| year.to_string()))
}

fn sleeve(width: Pixels, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .size_full()
        .p(width * 0.09)
        .text_color(theme.colors.on_sleeve)
        .text_size(width * 0.078)
        .line_height(relative(1.3))
}

fn sleeve_foot(name: &str, text: &'static str) -> Div {
    div()
        .flex()
        .mt_auto()
        .items_center()
        .gap(px(5.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(icon(name, px(16.)))
        .child(text)
}

/// File names have no spaces; lets the line break after separators.
fn breakable(name: &str) -> SharedString {
    name.replace('.', ".\u{200b}").replace('_', "_\u{200b}").into()
}

/// `focused` draws the focus ring. The view that owns a wall or shelf moves it with the arrow keys, so covers and
/// spines are no tab stops.
#[derive(Debug, Clone, Copy, Default)]
pub struct Standing {
    pub selected: bool,
    pub focused: bool,
}

/// A cover on the wall. It rises under the mouse. Add `on_click`.
pub fn cover(
    id: impl Into<ElementId>,
    title: &Title,
    library: Hsla,
    width: Pixels,
    Standing { selected, focused }: Standing,
    window: &mut Window,
    cx: &mut App,
) -> Button {
    let theme = theme(cx);
    let id = id.into();
    let hovered = window.use_keyed_state((id.clone(), "hover"), cx, |_, _| false);
    let up = *hovered.read(cx) || focused;
    let lift = transition(
        ElementId::from((id.clone(), "lift")),
        if up { px(LIFT) } else { px(0.) },
        Theme::pull(),
        window,
        cx,
    );
    let shadow = match (selected, focused, up) {
        (true, ..) => vec![ring(theme.colors.accent, 4.)],
        (_, true, _) => focus_ring(&theme),
        (_, _, true) => theme.shadow_pull.clone(),
        _ => theme.shadow_case.clone(),
    };
    let front = poster_or_sleeve(title, library, width, window, cx);
    let mut label = format!("{} {}", title.name(), title.year().map_or_else(String::new, |year| year.to_string()));
    if let Some(gap) = title.first_gap() {
        label = format!("{label}, {}", gap_text(gap));
    }
    Button::new(id)
        .focusable(false)
        .selected(selected)
        .accessibility_label(label)
        .flex_none()
        .w(width)
        .h(width * 1.5)
        .on_hover(move |inside, _, cx| {
            hovered.update(cx, |hovered, cx| {
                *hovered = *inside;
                cx.notify();
            });
        })
        .child(div().relative().top(-lift).rounded(theme.radius_case).shadow(shadow).child(front).when(
            selected,
            |case| {
                case.child(
                    div()
                        .absolute()
                        .left(px(6.))
                        .top(px(6.))
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(theme.radius_control.min(px(5.)))
                        .border(px(1.5))
                        .border_color(theme.colors.on_accent)
                        .bg(theme.colors.accent)
                        .text_color(theme.colors.on_accent)
                        .child(icon("check", px(16.))),
                )
            },
        ))
}

/// Room for something that is not there: dashed outline, icon and text.
pub fn hole(width: Pixels, height: Pixels, name: &str, text: impl Into<SharedString>, cx: &App) -> Div {
    let theme = theme(cx);
    let text = Some(text.into()).filter(|text| !text.is_empty());
    div()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .w(width)
        .h(height)
        .border_2()
        .border_dashed()
        .border_color(theme.colors.gap)
        .rounded(theme.radius_case)
        .text_color(theme.colors.gap)
        .text_size(theme.text.small)
        .child(icon(name, px(16.)))
        .children(text)
}
