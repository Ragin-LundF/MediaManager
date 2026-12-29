//! The libraries as spines on the left. The open one stands out into the page.

use gpui_kit::base::Button;
use gpui_kit::base::motion::transition;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, rems,
};
use mm_domain::ids::LibraryId;
use mm_domain::library::{Library, LibraryKind};

use crate::app::actions::{AddLibrary, Go, library_shortcut};
use crate::app::commands;
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::{LibraryData, Shelf, Trouble};
use crate::app::route::Route;
use crate::ui::RAIL_WIDTH;
use crate::ui::theme::{Theme, theme};
use crate::ui::widgets::Turned;
use crate::ui::widgets::controls::icon;

const SPINE: f32 = 158.;
const MIN_SPINE: f32 = 84.;
const SPACE: f32 = 5.;
const ADD: f32 = 46.;
/// Title bar, padding, and the button to add a library.
const REST: f32 = 52. + 20. + ADD;
/// Below this window height the counts go.
const TALL: f32 = 800.;

#[expect(clippy::cast_precision_loss, reason = "a few libraries")]
pub fn rail(current: Option<LibraryId>, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let libraries = LibraryData::global(cx).libraries().to_vec();
    let height = f32::from(window.viewport_size().height);
    let room = (height - REST) / libraries.len().max(1) as f32 - SPACE;
    let spine_height = px(room.clamp(MIN_SPINE, SPINE));
    let spines: Vec<_> = libraries
        .iter()
        .enumerate()
        .map(|(place, library)| {
            let is_current = current == Some(library.id);
            library_spine(place, library, is_current, spine_height, height >= TALL, window, cx).into_any_element()
        })
        .collect();
    div()
        .id("rail")
        .debug_selector(|| "rail".into())
        .role(Role::Navigation)
        .aria_label(t("shell.libraries"))
        .flex()
        .flex_col()
        .flex_none()
        .items_start()
        .gap(px(SPACE))
        .w(px(RAIL_WIDTH))
        .h_full()
        .overflow_y_scroll()
        .pt(px(12.))
        .pb(px(8.))
        .pl(px(8.))
        .bg(theme.colors.rail)
        .children(spines)
        .when(commands::read_only(cx).is_none(), |rail| {
            rail.child(
                Button::new("add-library")
                    .accessibility_label(t("shell.add_library"))
                    .flex_none()
                    .size(px(ADD))
                    .border(px(1.5))
                    .border_dashed()
                    .border_color(theme.colors.on_rail)
                    .rounded(theme.radius_case)
                    .text_color(theme.colors.on_rail)
                    .hover(|style| style.bg(theme.colors.hover))
                    .focus_visible(|style| style.bg(theme.colors.hover).border_color(theme.colors.focus))
                    .tooltip(|window, cx| Tooltip::new(t("shell.add_library")).build(window, cx))
                    .child(icon("plus", px(16.)))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(AddLibrary), cx)),
            )
        })
}

fn library_spine(
    place: usize,
    library: &Library,
    is_current: bool,
    height: Pixels,
    with_count: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let id = ElementId::from(("library", place));
    let hovered = window.use_keyed_state((id.clone(), "hover"), cx, |_, _| false);
    let width = match (is_current, *hovered.read(cx)) {
        (true, _) => 60.,
        (false, true) => 52.,
        (false, false) => 46.,
    };
    let width = transition(ElementId::from((id.clone(), "width")), px(width), Theme::pull(), window, cx);
    let count = LibraryData::global(cx).shelf(library.id).map(Shelf::count);
    let ink = theme.on_library();
    let below = if with_count { 30. } else { 9. };
    let name = Turned {
        text: library.name.clone().into(),
        family: theme.font_ui.clone(),
        weight: 700,
        size: rems(0.8125),
        color: ink,
        length: height - px(9. + 16. + 6. + below),
    };
    let is_offline = matches!(LibraryData::global(cx).trouble(library.id), Some(Trouble::DriveMissing { .. }));
    let is_music = library.kind == LibraryKind::Music;
    let label = if is_music { "music.library_label" } else { "shell.library_label" };
    let label = tr(label, &[("name", &library.name), ("n", &number(count.unwrap_or_default()))]);
    let label = if is_offline { format!("{label}, {}", t("shell.offline")) } else { label };
    let tip = match library_shortcut(place) {
        Some(_) => format!("{label}  ⌘{}", place + 1),
        None => label.clone(),
    };
    let route = Route::library(library.id);
    Button::new(id)
        .accessibility_label(label)
        .selected(is_current)
        .relative()
        .flex_col()
        .flex_none()
        .justify_start()
        .w(width)
        .h(height)
        .pt(px(9.))
        .gap(px(6.))
        .rounded_l(theme.radius_case)
        .border_2()
        .border_color(gpui_kit::transparent_black())
        .bg(theme.library_color(&library.color))
        .text_color(ink)
        .shadow(theme.shadow_case.clone())
        .focus_visible(|style| style.border_color(ink))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .on_hover(move |inside, _, cx| {
            hovered.update(cx, |hovered, cx| {
                *hovered = *inside;
                cx.notify();
            });
        })
        .child(icon(if is_offline { "wifi-off" } else { &library.icon }, px(16.)))
        .child(name)
        .when_some(count.filter(|_| with_count), |spine, count| {
            spine.child(
                div()
                    .absolute()
                    .bottom(px(8.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .text_size(theme.text.micro)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(number(count)),
            )
        })
        .on_click(move |_, window, cx| window.dispatch_action(Box::new(Go(route.clone())), cx))
}
