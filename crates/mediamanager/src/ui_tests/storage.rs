//! The page "Storage": how it is reached, and what it says about real folders.

use std::fs;
use std::time::Duration;

use gpui_kit::{TestAppContext, VisualTestContext, px};

use super::confirm::is_there;
use super::harness::{start, wait};
use super::movie::{go, real_library, route, wait_for};
use crate::app::actions::ShowStorage;
use crate::app::backend::Backend;
use crate::app::library_data::LibraryData;
use crate::app::route::Route;

#[gpui_kit::test]
fn menu_and_palette_lead_to_the_storage_page(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies?width=1000&height=700", cx);
    cx.dispatch_action(ShowStorage);
    assert_eq!(route(&workspace, cx), Route::Storage);
    // Four libraries on two drives.
    wait_for("drive-1-known", cx);
    assert!(!is_there("drive-2-known", cx) && is_there("stored-4", cx));
    let top = |cx: &mut VisualTestContext| cx.debug_bounds("drive-0-known").unwrap().top();
    let before = top(cx);
    cx.simulate_keystrokes("down down up");
    assert_eq!(top(cx), before - px(60.));
    cx.simulate_keystrokes("up up up down");
    assert_eq!(top(cx), before - px(60.), "it does not go beyond the top");
    cx.simulate_keystrokes("escape cmd-k");
    cx.simulate_input("show storage");
    cx.simulate_keystrokes("enter");
    assert_eq!(route(&workspace, cx), Route::Storage);
}

#[gpui_kit::test]
fn a_silent_drive_is_told_and_a_late_answer_counts(cx: &mut TestAppContext) {
    let (_, cx) = start("storage?width=1000&height=700&state=silent", cx);
    wait_for("drive-1-asking", cx);
    assert!(is_there("drive-0-known", cx) && is_there("stored-1", cx), "the others do not wait");
    let mut later = |seconds| {
        cx.executor().advance_clock(Duration::from_secs(seconds));
        cx.run_until_parked();
        ["drive-1-silent", "drive-1-known"].map(|drive| is_there(drive, cx))
    };
    assert_eq!(later(16), [true, false]);
    assert_eq!(later(60), [false, true]);
}

#[gpui_kit::test]
fn drives_show_even_if_the_sums_do_not(cx: &mut TestAppContext) {
    let (_, cx) = start("storage?width=1000&height=700&state=error", cx);
    wait_for("stored-not", cx);
    assert!(is_there("drive-1-known", cx) && !is_there("stored-1", cx));
}

#[gpui_kit::test]
fn a_drive_that_goes_away_shows_at_once(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = real_library(temp.path(), &["Salt Road (1998)"], cx);
    go(&workspace, Route::Storage, cx);
    wait_for("drive-0-known", cx);
    wait_for("stored-1", cx);

    fs::rename(temp.path().join("Films"), temp.path().join("away")).unwrap();
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    app.start_scan(library);
    wait(cx, "the drive is away", move |_, cx| LibraryData::global(cx).trouble(library).is_some());
    wait_for("drive-0-away", cx);
    // What was there at the last scan is still said.
    assert!(is_there("stored-1", cx));
}
