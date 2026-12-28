use gpui_kit::TestAppContext;

use super::harness::start;
use crate::app::library_look::{Layout, LibraryLook};
use crate::app::route::Route;

#[gpui_kit::test]
fn five_thousand_titles_scroll_and_open_by_keyboard(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    assert!(cx.debug_bounds("titles").is_some());
    for _ in 0..30 {
        cx.simulate_keystrokes("down");
    }
    cx.simulate_keystrokes("right enter");
    let route = workspace.read_with(cx, |workspace, _| workspace.route().clone());
    assert!(matches!(route, Route::Movie(_) | Route::Match(_)), "{route:?}");
}

#[gpui_kit::test]
fn posters_and_names_on_the_rail_load_in_the_background(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies", cx);
    let ready = cx.update(|_, cx| crate::ui::images::ready(cx));
    assert!(ready > 20, "{ready}");
}

#[gpui_kit::test]
fn v_goes_through_the_layouts(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/series", cx);
    for expected in [Layout::Shelf, Layout::Table, Layout::Posters] {
        cx.simulate_keystrokes("v");
        assert_eq!(cx.update(|_, cx| cx.global::<LibraryLook>().layout), expected);
        assert!(cx.debug_bounds("titles").is_some());
    }
}

#[gpui_kit::test]
fn escape_takes_back_selection_then_filter(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies?gap=poster", cx);
    assert!(cx.debug_bounds("counter").is_some(), "a gap has an action");
    cx.simulate_keystrokes("cmd-a escape");
    assert!(cx.debug_bounds("counter").is_some(), "the filter is still there");
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("counter").is_none());
}

#[gpui_kit::test]
fn a_fixed_gap_answers_with_a_toast(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies?gap=nfo", cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("toast").is_some());
}
