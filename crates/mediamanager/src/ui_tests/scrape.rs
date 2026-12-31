//! The queue of files without a title.

use std::sync::atomic::Ordering;
use std::time::Duration;

use gpui_kit::{TestAppContext, VisualTestContext};
use mm_domain::ids::{ItemRef, LibraryId};

use super::harness::{start, wait};
use super::movie::{click, go, movie_named, route, stored, titles, wait_for};
use super::providers::matching_library;
use crate::app::backend::{Backend, has_ended};
use crate::app::demo::link::Link;
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::title::Gap;

fn shows(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    cx.debug_bounds(selector).is_some()
}

fn unmatched(library: LibraryId, cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| titles(library, cx).iter().filter(|title| title.has(Gap::Match)).count())
}

#[gpui_kit::test]
fn single_keys_go_through_the_queue_and_back(cx: &mut TestAppContext) {
    let (workspace, cx) = start("match/movies", cx);
    cx.simulate_keystrokes("1");
    assert!(shows("match-at-1", cx) && shows("flight", cx), "the next file is there while the cover still flies");
    cx.executor().advance_clock(Duration::from_secs(1));
    assert!(!shows("flight", cx) && shows("done-title", cx));
    cx.simulate_keystrokes("right enter s n");
    assert!(shows("match-at-4", cx));
    cx.simulate_keystrokes("z z");
    assert!(shows("match-at-2", cx));
    cx.simulate_keystrokes("z cmd-z z");
    assert!(shows("match-at-0", cx) && !shows("done-title", cx));

    click("candidate-2", cx);
    cx.simulate_keystrokes("2");
    assert!(shows("match-at-2", cx), "after a click the keys still work");

    cx.simulate_keystrokes(&["s"; 44].join(" "));
    assert!(shows("match-done", cx));
    cx.simulate_keystrokes("z");
    assert!(shows("match-at-45", cx));
    cx.simulate_keystrokes("s enter");
    cx.run_until_parked();
    assert!(!matches!(route(&workspace, cx), Route::Match(..)));
}

#[gpui_kit::test]
fn typing_a_title_decides_nothing(cx: &mut TestAppContext) {
    let (workspace, cx) = start("match/series", cx);
    cx.simulate_keystrokes("/");
    cx.simulate_input("1 zzz n");
    assert!(shows("match-at-0", cx));
    cx.simulate_keystrokes("enter");
    assert!(shows("match-message", cx), "nothing was found");
    cx.simulate_keystrokes("1 enter");
    assert!(shows("match-at-0", cx));
    cx.simulate_keystrokes("escape");
    assert!(shows("candidate-1", cx), "back to the suggestions");

    cx.simulate_keystrokes("/ escape 1");
    assert!(shows("match-at-1", cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!matches!(route(&workspace, cx), Route::Match(..)));
}

#[gpui_kit::test]
fn album_artist_and_year_are_searched_on_their_own(cx: &mut TestAppContext) {
    let (_, cx) = start("match/music", cx);
    cx.simulate_keystrokes("/ tab tab cmd-a 9 5 enter");
    assert!(!shows("PushButton suggestions", cx), "half a year is not searched");
    cx.simulate_keystrokes("cmd-a 1 9 9 5 enter");
    assert!(shows("PushButton suggestions", cx) && shows("match-at-0", cx));
    // The new title takes the place of the old one.
    cx.simulate_keystrokes("/ backspace enter");
    cx.simulate_input("zzz");
    assert!(!shows("match-message", cx), "nothing to search for yet");
    cx.simulate_keystrokes("enter");
    assert!(shows("match-message", cx));
}

#[gpui_kit::test]
fn waiting_says_which_source_is_asked(cx: &mut TestAppContext) {
    let (_, cx) = start("match/music?state=searching", cx);
    assert!(shows("match-waiting", cx) && shows("match-progress", cx));
}

#[gpui_kit::test]
fn without_a_key_there_is_a_way_to_the_settings(cx: &mut TestAppContext) {
    let (_, cx) = start("match/movies?state=key", cx);
    cx.simulate_keystrokes("1");
    assert!(shows("match-message", cx) && shows("match-at-0", cx));
    let windows = cx.windows().len();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), windows + 1);
}

#[gpui_kit::test]
fn matching_one_title_leads_back_to_it(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    let movie = Link::parse("movie/movies-9").route;
    go(&workspace, movie.clone(), cx);
    cx.simulate_keystrokes("m");
    assert!(shows("match-at-0", cx));
    cx.simulate_keystrokes("2");
    cx.run_until_parked();
    assert_eq!(route(&workspace, cx), movie);
}

#[gpui_kit::test]
fn a_choice_is_saved_a_moment_later_unless_it_is_undone(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let names = ["Salt Road (1998)", "Tin Moon (2003)", "Late Ferry (2010)"];
    let (workspace, library, _, cx) = matching_library(temp.path(), &names, cx);
    go(&workspace, Route::Match(library, None), cx);
    wait_for("PushButton one-by-one", cx);
    click("PushButton one-by-one", cx);
    wait_for("candidate-1", cx);

    cx.simulate_keystrokes("1 z");
    wait(cx, "time passes", |_, _| true);
    cx.executor().advance_clock(Duration::from_secs(20));
    cx.run_until_parked();
    assert_eq!(unmatched(library, cx), 3, "undone in time");

    cx.simulate_keystrokes("2");
    wait_for("match-at-1", cx);
    assert_eq!(unmatched(library, cx), 3, "still held");
    wait(cx, "the second candidate is saved", move |_, cx| {
        titles(library, cx).iter().any(|title| title.name().ends_with(" Again"))
    });

    // What is stored already comes back as well.
    cx.simulate_keystrokes("z");
    wait_for("match-at-0", cx);
    wait(cx, "the match is taken back", move |_, cx| {
        titles(library, cx).iter().filter(|title| title.has(Gap::Match)).count() == 3
    });
    wait_for("candidate-1", cx);
    cx.simulate_keystrokes("n");
    wait(cx, "the file is hidden", move |_, cx| {
        titles(library, cx).iter().filter(|title| title.is_hidden()).count() == 1
    });

    // Leaving saves what is still held.
    wait_for("candidate-1", cx);
    cx.simulate_keystrokes("1 escape");
    wait(cx, "saved after leaving", move |_, cx| {
        titles(library, cx).iter().filter(|title| title.has(Gap::Match)).count() == 1
    });
}

#[gpui_kit::test]
fn a_single_match_is_undone_from_its_page(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, _, cx) = matching_library(temp.path(), &["Salt Road (1998)"], cx);
    // Its news about the video would take the place of the Undo.
    wait(cx, "the video was read", |_, cx| {
        let jobs = LibraryData::global(cx).jobs();
        jobs.len() == 2 && jobs.iter().all(has_ended)
    });
    let id = movie_named(library, "Salt Road", cx);
    go(&workspace, Route::Movie(id), cx);
    go(&workspace, Route::Match(library, Some([ItemRef::Movie(id)].into())), cx);
    wait_for("candidate-1", cx);
    cx.simulate_keystrokes("2");
    wait_for("undo-toast", cx);
    assert_eq!((route(&workspace, cx), stored(id, cx).metadata.title.as_str()), (Route::Movie(id), "Salt Road Again"));
    // It slides in.
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    click("undo-toast", cx);
    for _ in 0..500 {
        cx.run_until_parked();
        if stored(id, cx).metadata.title == "Salt Road" {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the match stays");
}

#[gpui_kit::test]
fn a_choice_that_cannot_be_saved_comes_back(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let names = ["Salt Road (1998)", "Tin Moon (2003)", "Late Ferry (2010)"];
    let (workspace, library, world, cx) = matching_library(temp.path(), &names, cx);
    go(&workspace, Route::Match(library, None), cx);
    wait_for("PushButton one-by-one", cx);
    click("PushButton one-by-one", cx);
    wait_for("candidate-1", cx);

    world.is_broken.store(true, Ordering::Relaxed);
    cx.simulate_keystrokes("1");
    wait_for("candidate-1", cx);
    cx.simulate_keystrokes("s s");
    cx.executor().advance_clock(Duration::from_secs(6));
    wait_for("not-saved", cx);
    assert!(shows("match-at-0", cx));
    world.is_broken.store(false, Ordering::Relaxed);
    wait_for("candidate-1", cx);
    cx.simulate_keystrokes("1");
    wait(cx, "saved now", move |_, cx| titles(library, cx).iter().any(|title| !title.has(Gap::Match)));
}

#[gpui_kit::test]
fn closing_the_window_waits_for_the_last_choice(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, _, cx) = matching_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    let id = movie_named(library, "Salt Road", cx);
    go(
        &workspace,
        Route::Match(library, Some([ItemRef::Movie(id), ItemRef::Movie(movie_named(library, "Tin Moon", cx))].into())),
        cx,
    );
    wait_for("PushButton one-by-one", cx);
    click("PushButton one-by-one", cx);
    wait_for("candidate-1", cx);
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    cx.simulate_keystrokes("2 cmd-w");
    for _ in 0..500 {
        cx.run_until_parked();
        if cx.windows().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(cx.windows().len(), 0);
    let movie = cx.foreground_executor.block_test(app.movie(id)).unwrap().unwrap();
    assert_eq!(movie.metadata.title, "Salt Road Again");
}

#[gpui_kit::test]
fn a_job_matches_the_clear_cases(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, _, cx) = matching_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    let id = movie_named(library, "Salt Road", cx);
    go(&workspace, Route::Match(library, None), cx);
    wait_for("PushButton start-matching", cx);
    click("PushButton one-by-one", cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.simulate_keystrokes("shift-enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    wait(cx, "all have a title", move |_, cx| titles(library, cx).iter().all(|title| !title.has(Gap::Match)));
    assert_eq!(stored(id, cx).metadata.title, "Salt Road");
}

/// The title that is stored after `keys`, which come while the first choice is still being saved.
fn stored_after(keys: &str, cx: &mut TestAppContext) -> String {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, world, cx) = matching_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    let id = movie_named(library, "Salt Road", cx);
    let items = [ItemRef::Movie(id), ItemRef::Movie(movie_named(library, "Tin Moon", cx))];
    go(&workspace, Route::Match(library, Some(items.into())), cx);
    wait_for("PushButton one-by-one", cx);
    click("PushButton one-by-one", cx);
    wait_for("candidate-1", cx);
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();

    world.is_slow.store(true, Ordering::Relaxed);
    cx.simulate_keystrokes("2");
    cx.executor().advance_clock(Duration::from_secs(6));
    cx.run_until_parked();
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
    assert!(!matches!(route(&workspace, cx), Route::Match(..)));
    world.is_slow.store(false, Ordering::Relaxed);
    assert!(app.finish(Duration::from_secs(10)));
    let movie = cx.foreground_executor.block_test(app.movie(id)).unwrap().unwrap();
    if movie.metadata.ids.is_empty() { "no match".to_owned() } else { movie.metadata.title }
}

#[gpui_kit::test]
fn an_undo_counts_although_the_page_closes_while_the_choice_is_saved(cx: &mut TestAppContext) {
    assert_eq!(stored_after("z escape", cx), "no match");
}

#[gpui_kit::test]
fn the_last_choice_wins_although_the_page_closes_while_the_first_is_saved(cx: &mut TestAppContext) {
    assert_eq!(stored_after("z 1 escape", cx), "Salt Road");
}

#[gpui_kit::test]
fn the_end_of_the_session_waits_for_the_last_choice(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, world, cx) = matching_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    let id = movie_named(library, "Salt Road", cx);
    let items = [ItemRef::Movie(id), ItemRef::Movie(movie_named(library, "Tin Moon", cx))];
    go(&workspace, Route::Match(library, Some(items.into())), cx);
    wait_for("PushButton one-by-one", cx);
    click("PushButton one-by-one", cx);
    wait_for("candidate-1", cx);
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    world.is_slow.store(true, Ordering::Relaxed);
    cx.simulate_keystrokes("2");
    let answer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        world.is_slow.store(false, Ordering::Relaxed);
    });
    cx.app.borrow_mut().shutdown();
    let movie = cx.foreground_executor.block_test(app.movie(id)).unwrap().unwrap();
    assert_eq!(movie.metadata.title, "Salt Road Again");
    answer.join().unwrap();
}
