use std::fs;

use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};

use super::harness::{start, start_real, wait};
use crate::app::library_data::LibraryData;
use crate::app::route::Route;

#[gpui_kit::test]
fn enter_and_escape_walk_through_the_steps(cx: &mut TestAppContext) {
    let (workspace, cx) = start("welcome", cx);
    let is_on = |step: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(step).is_some();
    assert!(is_on("step Look", cx));
    cx.simulate_keystrokes("escape");
    assert!(is_on("step Look", cx), "there is nothing before the first step");
    cx.simulate_keystrokes("enter enter enter");
    assert!(is_on("step Key", cx));
    cx.simulate_keystrokes("escape");
    assert!(is_on("step Libraries", cx));
    cx.simulate_keystrokes("enter enter");
    let route = workspace.read_with(cx, |workspace, _| workspace.route().clone());
    assert!(matches!(route, Route::Library { .. }), "without a key too");
}

#[gpui_kit::test]
fn without_a_library_there_is_no_next_step(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let series = temp.path().join("Serien");
    fs::create_dir_all(series.join("Tidewater/Staffel 1")).unwrap();
    fs::write(series.join("Tidewater/Staffel 1/Tidewater S01E01.mkv"), b"not a video").unwrap();
    let (_, cx) = start_real(&temp.path().join("data"), cx);
    cx.simulate_keystrokes("enter enter enter");
    assert!(cx.debug_bounds("step Libraries").is_some(), "stays here");

    let button = cx.debug_bounds("PushButton add-library").expect("the button");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();
    cx.simulate_path_prompt_response(|_| Some(vec![series.clone()]));
    for _ in 0..200 {
        cx.run_until_parked();
        if cx.debug_bounds("new library").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    cx.simulate_keystrokes("enter");
    wait(cx, "the series are a library", |_, cx| {
        LibraryData::global(cx).libraries().iter().any(|library| library.kind == mm_domain::library::LibraryKind::Tv)
    });
    // The next step would ask the real keychain, so the test ends here.
    assert!(cx.debug_bounds("step Libraries").is_some());
}
