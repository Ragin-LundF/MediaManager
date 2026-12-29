//! The themes, each as a small library in its own colours, font and board.

use gpui_kit::base::{Radio, RadioGroup};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Axis, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, img, px,
};
use mm_domain::rows::ImageRef;

use crate::app::actions::{SetTheme, theme_name};
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::app::title::Title;
use crate::ui::images;
use crate::ui::settings::row::explanation;
use crate::ui::theme::{THEMES, Theme, theme};
use crate::ui::widgets::controls::{focus_ring, icon};
use crate::ui::widgets::shelf::board_of;

const COVERS: usize = 4;
const COVER_WIDTH: f32 = 40.;
/// Stand-ins for covers while there are none.
const PAPER: [&str; COVERS] = ["violet", "orange", "blue", "green"];

/// A click changes the whole app at once.
pub fn theme_gallery(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let current = theme(cx).name;
    let posters = posters(cx);
    let cards: Vec<_> = THEMES
        .into_iter()
        .enumerate()
        .map(|(index, name)| card(index, name, name == current, &posters, window, cx))
        .collect();
    RadioGroup::new("themes")
        .axis(Axis::Horizontal)
        .aria_label(t("settings.theme"))
        .grid()
        .grid_cols(3)
        .gap(px(18.))
        .py(px(8.))
        .children(cards)
}

fn card(
    index: usize,
    name: &'static str,
    chosen: bool,
    posters: &[ImageRef],
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let text = theme_name(name);
    let (title, idea) = text.split_once(": ").unwrap_or((text, ""));
    let preview = preview(&Theme::new(name, theme.dark), posters, window, cx);
    let frame = if chosen { theme.colors.accent } else { theme.colors.line_strong };
    Radio::new(name)
        .checked(chosen)
        .set_position(index + 1, THEMES.len())
        .accessibility_label(text)
        .on_change(move |_, _, window, cx| window.dispatch_action(Box::new(SetTheme(name)), cx))
        .debug_selector(move || format!("theme {name}"))
        .flex()
        .flex_col()
        .items_start()
        .gap(px(2.))
        .rounded(theme.radius_panel)
        .focus_visible(|style| style.shadow(focus_ring(&theme)))
        .child(
            div()
                .w_full()
                .h(px(150.))
                .overflow_hidden()
                .rounded(theme.radius_panel)
                .border_2()
                .border_color(frame)
                .child(preview),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .mt(px(4.))
                .font_weight(FontWeight::BOLD)
                .child(SharedString::from(title))
                .when(chosen, |name| name.child(icon("check", px(16.)))),
        )
        .child(explanation(idea, cx))
}

fn preview(look: &Theme, posters: &[ImageRef], window: &Window, cx: &mut App) -> Div {
    let colors = &look.colors;
    let spine = |color: &str, open: bool| {
        div().w(px(if open { 18. } else { 13. })).h(px(27.)).rounded_l(look.radius_case).bg(look.library_color(color))
    };
    let rail = div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(3.))
        .w(px(22.))
        .h_full()
        .pt(px(9.))
        .pl(px(4.))
        .bg(colors.rail)
        .children([spine("red", true), spine("teal", false), spine("orange", false)]);
    let label = div()
        .px(px(6.))
        .rounded(look.radius_control.min(px(4.)))
        .bg(colors.accent)
        .text_color(colors.on_accent)
        .font_family(look.font_ui.clone())
        .font_weight(FontWeight::BOLD)
        .text_size(px(10.))
        .line_height(px(16.))
        .child("38");
    let title = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(12.))
        .h(px(24.))
        .font_family(look.font_title.clone())
        .font_weight(look.title_weight)
        .text_size(px(17. * look.title_scale))
        .line_height(px(24.))
        .child(look.title_case(t("settings.movies")))
        .child(label);
    let covers = (0..COVERS).map(|place| cover(place, posters.get(place).copied(), look, window, cx));
    let covers: Vec<_> = covers.collect();
    let shelf = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .pt(px(12.))
        .child(title)
        .child(div().flex().gap(px(9.)).px(px(12.)).pt(px(14.)).children(covers))
        .child(board_of(look));
    div().flex().size_full().bg(colors.bg).text_color(colors.text).child(rail).child(shelf)
}

fn cover(place: usize, poster: Option<ImageRef>, look: &Theme, window: &Window, cx: &mut App) -> Div {
    let paper: Hsla = look.library_color(PAPER[place]);
    let picture = poster.and_then(|poster| images::cover(poster, px(COVER_WIDTH), window, cx));
    div()
        .flex_none()
        .w(px(COVER_WIDTH))
        .h(px(COVER_WIDTH * 1.5))
        .overflow_hidden()
        .rounded(look.radius_case)
        .bg(paper)
        .shadow(look.shadow_case.clone())
        .map(|cover| match picture {
            Some(picture) => cover.child(img(picture).size_full().rounded(look.radius_case)),
            None => cover.child(div().mt(px(12.)).mx(px(6.)).h(px(4.)).bg(look.on_library().opacity(0.7))),
        })
}

/// Posters from the user's own shelves.
fn posters(cx: &App) -> Vec<ImageRef> {
    let data = LibraryData::global(cx);
    let shelves = data.libraries().iter().filter_map(|library| data.shelf(library.id));
    // The covers of the gallery are not square.
    let titles = shelves.flat_map(|shelf| shelf.titles.iter()).filter(|title| !title.is_music());
    titles.filter_map(Title::poster).take(COVERS).collect()
}
