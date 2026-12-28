use gpui_kit::TestAppContext;

use super::harness::start;

#[gpui_kit::test]
fn the_main_window_opens_and_closes(cx: &mut TestAppContext) {
    let (_, cx) = start(cx);
    assert!(cx.debug_bounds("empty-state").is_some(), "the window draws its content");

    cx.simulate_keystrokes("cmd-w");
    assert_eq!(cx.windows().len(), 0);
}
