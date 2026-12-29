use gpui_kit::base::Button;
use gpui_kit::base::motion::transition;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, ElementId, FontWeight, Hsla, ObjectFit, ParentElement as _, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, div, img, px, relative,
};

use mm_domain::rows::ImageRef;

use super::{aspect, gap_text};
use crate::app::listing::Listing;
use crate::app::title::{Gap, Title};
use crate::ui::images;
use crate::ui::theme::{Theme, theme};
use crate::ui::widgets::controls::{focus_ring, icon, ring};

/// How far a hovered cover rises.
const LIFT: f32 = 6.;

/// A title's front, 2:3 or square for music: its poster, or a blank sleeve that says what is missing. Without motion or
/// states.
pub fn poster_or_sleeve(title: &Title, library: Hsla, width: Pixels, window: &Window, cx: &mut App) -> Div {
    let theme = theme(cx);
    let listing = title.listing();
    let case = div()
        .relative()
        .flex_none()
        .w(width)
        .h(width * aspect(title))
        .rounded(theme.radius_case)
        .overflow_hidden()
        .bg(theme.colors.sleeve);
    let foot = title.has(Gap::Poster).then(|| sleeve_foot("image", gap_text(Gap::Poster, listing)));
    match (title.poster(), listing) {
        (Some(image), _) => case.children(images::cover(image, width, window, cx).map(|picture| {
            let picture = img(picture).size_full().rounded(theme.radius_case);
            if title.is_music() { picture.object_fit(ObjectFit::Cover) } else { picture }
        })),
        // The name of an artist is known without a match.
        (None, Listing::Artists) => case.child(square_sleeve(title.name(), "", width, &theme).children(foot)),
        (None, _) if title.has(Gap::Match) => {
            case.child(unknown_sleeve(&title.file_name, library, width, aspect(title), &theme))
        }
        (None, Listing::Albums) => {
            let artist = title.artist().map_or("", |(_, name)| name);
            case.child(square_sleeve(title.name(), artist, width, &theme).children(foot))
        }
        (None, _) => {
            let foot = sleeve_foot("image", gap_text(Gap::Poster, listing));
            case.child(blank_sleeve(title.name(), title.year(), width, &theme).child(foot))
        }
    }
}

/// The front of something that is not in the library: its poster, or its name on a blank sleeve. `music`: it is an album
/// or artist, with this artist.
pub fn poster_or_name(
    poster: Option<ImageRef>,
    name: &str,
    year: Option<u16>,
    music: Option<&str>,
    width: Pixels,
    window: &Window,
    cx: &mut App,
) -> Div {
    let theme = theme(cx);
    let case = div()
        .relative()
        .flex_none()
        .w(width)
        .h(width * if music.is_some() { 1. } else { 1.5 })
        .rounded(theme.radius_case)
        .overflow_hidden()
        .bg(theme.colors.sleeve);
    match (poster, music) {
        (None, Some(artist)) => case.child(square_sleeve(name, artist, width, &theme)),
        (None, None) => case.child(blank_sleeve(name, year, width, &theme)),
        (Some(image), _) => case.children(images::cover(image, width, window, cx).map(|picture| {
            let picture = img(picture).size_full().rounded(theme.radius_case);
            if music.is_some() { picture.object_fit(ObjectFit::Cover) } else { picture }
        })),
    }
}

/// The sleeve of a file nobody recognised: a sticker with its name.
fn unknown_sleeve(file_name: &SharedString, library: Hsla, width: Pixels, aspect: f32, theme: &Theme) -> Div {
    let is_square = aspect <= 1.;
    let paper = theme.on_library();
    let label = div()
        .mt(width * if is_square { 0.03 } else { 0.13 })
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
                .when(is_square, |name| name.line_clamp(4).text_ellipsis())
                .child(breakable(file_name)),
        );
    sleeve(width, theme).child(label).child(sleeve_foot("sleeve", gap_text(Gap::Match, Listing::Albums)))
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

/// The sleeve of an album or artist without a picture. The title gives way, so that the artist is always there.
fn square_sleeve(name: &str, artist: &str, width: Pixels, theme: &Theme) -> Div {
    let longest = name.split_whitespace().map(|word| word.chars().count()).max().unwrap_or_default();
    let fits_word = 0.82 / (0.58 * f32::from(u8::try_from(longest + 1).unwrap_or(u8::MAX)));
    let size = fits_word.clamp(0.08, if name.chars().count() > 22 { 0.1 } else { 0.13 });
    sleeve(width, theme)
        .child(
            div()
                .flex_none()
                .font_family(theme.font_title.clone())
                .font_weight(theme.title_weight)
                .text_size(width * size * theme.title_scale)
                .line_height(relative(1.1))
                .line_clamp(3)
                .text_ellipsis()
                .child(theme.title_case(name)),
        )
        .child(div().flex_none().mt(width * 0.05).line_clamp(2).text_ellipsis().child(artist.to_owned()))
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

/// "Title 1999, No poster". An album also has its artist and all its gaps.
fn spoken(title: &Title) -> String {
    let year = title.year().map_or_else(String::new, |year| year.to_string());
    if title.is_music() {
        let gaps = Gap::ALL.into_iter().filter(|gap| title.has(*gap)).map(|gap| gap_text(gap, title.listing()));
        let artist = title.artist().map_or("", |(_, name)| name);
        let parts = [title.name(), artist, &year].into_iter().chain(gaps).filter(|part| !part.is_empty());
        return parts.collect::<Vec<_>>().join(", ");
    }
    let label = format!("{} {year}", title.name());
    match title.first_gap() {
        Some(gap) => format!("{label}, {}", gap_text(gap, title.listing())),
        None => label,
    }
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
    let label = spoken(title);
    Button::new(id)
        .focusable(false)
        .selected(selected)
        .accessibility_label(label)
        .flex_none()
        .w(width)
        .h(width * aspect(title))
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
