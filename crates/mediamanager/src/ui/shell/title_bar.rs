use gpui_kit::base::Button;
use gpui_kit::component::TitleBar;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Stateful, StatefulInteractiveElement as _,
    Styled as _, Window, div, px, relative,
};
use mm_domain::library::{Library, LibraryKind};

use super::{WIDE, Workspace};
use crate::app::actions::{Go, OpenPalette, OpenSettings};
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::ui::jobs;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{KeyHint, PushButton, Segment, focus_ring, icon, segments};

const HEIGHT: f32 = 52.;
/// The space the traffic lights take, which `TitleBar` leaves free.
const LIGHTS: f32 = 80.;

/// `bare` is an empty bar that only moves the window.
pub fn title_bar(
    workspace: &Workspace,
    bare: bool,
    window: &Window,
    cx: &mut Context<Workspace>,
) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let bar = TitleBar::new().h(px(HEIGHT)).bg(theme.colors.surface).border_color(theme.colors.line);
    if bare {
        return bar;
    }
    let width = window.viewport_size().width;
    let wide = width >= px(WIDE);
    let lights = if window.is_fullscreen() { px(16.) } else { px(LIGHTS) };
    let library = workspace.library.and_then(|id| LibraryData::global(cx).library(id)).cloned();
    bar.when(window.is_fullscreen(), |bar| bar.pl(lights)).child(
        div()
            .flex()
            .items_center()
            .h_full()
            .w(width - lights)
            .pl(px(12.))
            .pr(px(12.))
            .gap(px(12.))
            // Both sides take the same room, so the search field stays in the middle.
            .child(
                div()
                    .flex()
                    .flex_1()
                    .flex_basis(relative(0.))
                    .children(library.map(|library| heading(&library, workspace.route(), cx))),
            )
            .child(still("search-slot").w(px(if wide { 380. } else { 220. })).child(search_field(wide, cx)))
            .child(
                div().flex().flex_1().flex_basis(relative(0.)).justify_end().child(
                    still("tools")
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .children(jobs::indicator(workspace.activity_open, wide, cx))
                        .child(
                            PushButton::icon("settings", "settings", t("shell.settings"))
                                .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx)),
                        ),
                ),
            ),
    )
}

/// Clicks on controls must not reach the bar: a double click there zooms the window.
fn still(id: &'static str) -> Stateful<Div> {
    div().id(id).flex_none().on_click(|_, _, cx| cx.stop_propagation())
}

fn heading(library: &Library, route: &Route, cx: &gpui_kit::App) -> Div {
    let theme = theme(cx);
    let id = library.id;
    let on_sets = matches!(route, Route::Sets(_));
    let has_sets = library.kind.has_movies() && matches!(route, Route::Sets(_) | Route::Library { .. });
    let on_artists = matches!(route, Route::Artists(_));
    let is_music = library.kind == LibraryKind::Music && (on_artists || matches!(route, Route::Library { .. }));
    let go = |route: Route| {
        move |window: &mut Window, cx: &mut gpui_kit::App| window.dispatch_action(Box::new(Go(route.clone())), cx)
    };
    div()
        .flex()
        .min_w_0()
        .items_center()
        .gap(px(16.))
        .child(
            div()
                .debug_selector(|| "heading".into())
                .min_w_0()
                .truncate()
                .font_family(theme.font_title.clone())
                .font_weight(theme.title_weight)
                .text_size(theme.text.h2 * theme.title_scale)
                .line_height(relative(1.2))
                .child(theme.title_case(&library.name)),
        )
        .when(has_sets, |heading| {
            heading.child(still("titles-or-sets").child(segments(
                "titles-sets",
                t("library.view"),
                vec![
                    Segment::new(t("shell.titles"), !on_sets, go(Route::library(id))),
                    Segment::new(t("shell.sets"), on_sets, go(Route::Sets(id))),
                ],
                cx,
            )))
        })
        .when(is_music, |heading| {
            heading.child(still("albums-or-artists").child(segments(
                "albums-artists",
                t("library.view"),
                vec![
                    Segment::new(t("music.albums"), !on_artists, go(Route::library(id))),
                    Segment::new(t("music.artists"), on_artists, go(Route::Artists(id))),
                ],
                cx,
            )))
        })
}

fn search_field(wide: bool, cx: &gpui_kit::App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let text = theme.colors.text;
    Button::new("search")
        .accessibility_label(t("shell.search"))
        .w_full()
        .h(px(32.))
        .pl(px(11.))
        .pr(px(8.))
        .gap(px(9.))
        .rounded(theme.radius_control)
        .border_1()
        .border_color(theme.colors.line_strong)
        .bg(theme.colors.surface_sunken)
        .text_size(theme.text.body)
        .text_color(theme.colors.text_muted)
        .hover(move |style| style.text_color(text))
        .focus_visible(|style| style.shadow(focus_ring(&theme)))
        .child(icon("search", px(if wide { 16. } else { 15. })))
        .child(div().flex_1().min_w_0().truncate().line_height(relative(1.3)).child(t(if wide {
            "shell.search"
        } else {
            "shell.search_short"
        })))
        .child(KeyHint("⌘K".into()))
        .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenPalette), cx))
}
