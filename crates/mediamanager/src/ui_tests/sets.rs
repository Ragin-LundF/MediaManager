//! Movie sets on a real library.

use std::time::Duration;

use gpui_kit::{TestAppContext, VisualTestContext};
use mm_domain::ids::{ItemRef, LibraryId, MovieSetId};
use mm_domain::locks::LockedFields;
use mm_domain::movies::MovieSet;

use super::harness::{start, wait};
use super::movie::{click, go, movie_named, real_library, route, titles, wait_for};
use super::providers::matching_library;
use crate::app::backend::Backend;
use crate::app::route::Route;
use crate::app::title::TitleRow;

fn members(library: LibraryId, cx: &gpui_kit::App) -> usize {
    let titles = titles(library, cx);
    let in_a_set = |row: &TitleRow| matches!(row, TitleRow::Movie(row) if row.set_id.is_some());
    titles.iter().filter(|title| in_a_set(&title.row)).count()
}

#[gpui_kit::test]
fn a_set_is_created_filled_and_taken_apart(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = real_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    go(&workspace, Route::Sets(library), cx);
    wait_for("empty", cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(route(&workspace, cx), Route::EditSet(library, MovieSetId::NEW));
    wait_for("field-name", cx);
    cx.simulate_input("Harbour Stories");
    cx.simulate_keystrokes("cmd-s");
    wait_for("set-search", cx);
    assert!(matches!(route(&workspace, cx), Route::Set(_, id) if id != MovieSetId::NEW));

    // Both at once: the second change waits for the first one.
    click("set-search", cx);
    cx.simulate_input("salt");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("tin moon");
    cx.simulate_keystrokes("enter");
    wait(cx, "both movies are in the set", move |_, cx| members(library, cx) == 2);
    assert!(cx.debug_bounds("set-movie-1").is_some());

    click("PushButton take-out-0", cx);
    wait(cx, "one left the set", move |_, cx| members(library, cx) == 1);
    let salt_road = ItemRef::Movie(movie_named(library, "Salt Road", cx));
    let left = cx.update(|_, cx| {
        titles(library, cx).iter().any(|title| {
            title.item() == salt_road && matches!(&title.row, TitleRow::Movie(row) if row.set_id.is_none())
        })
    });
    assert!(left, "the first one went");

    cx.simulate_keystrokes("escape");
    assert_eq!(route(&workspace, cx), Route::Sets(library), "the form is not in the way back");
}

#[gpui_kit::test]
fn sets_open_from_the_overview_and_show_their_movies(cx: &mut TestAppContext) {
    let (_, cx) = start("set/movies-2", cx);
    assert!(cx.debug_bounds("set-movie-3").is_some());
    assert!(cx.debug_bounds("set-movie-4").is_none());
}

#[gpui_kit::test]
fn the_label_leaves_only_sets_that_lack_a_movie(cx: &mut TestAppContext) {
    let (_, cx) = start("sets/movies", cx);
    let is_there = |selector, cx: &mut VisualTestContext| cx.debug_bounds(selector).is_some();
    // The second one is complete.
    assert!(is_there("set-card-1", cx) && is_there("set-card-2", cx) && is_there("hole-200000", cx));
    click("gap-incomplete", cx);
    assert!(is_there("set-card-1", cx) && !is_there("set-card-2", cx));
    click("gap-incomplete", cx);
    assert!(is_there("set-card-2", cx));
}

/// Outside of [`wait`]: whatever arrives while this blocks needs the app for itself.
pub fn wait_for_answer<T>(
    cx: &mut VisualTestContext,
    ask: impl Fn(&mm_app::App) -> mm_app::Reply<T>,
    is_right: impl Fn(T) -> bool,
) {
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    for _ in 0..1000 {
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
        if is_right(cx.foreground_executor.block_test(ask(&app)).unwrap()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the answer never came");
}

#[gpui_kit::test]
fn missing_movies_are_holes_and_the_others_still_move(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, _, cx) = matching_library(temp.path(), &["Salt Road (1950)", "Tin Moon (1960)"], cx);
    let movies = ["Salt Road", "Tin Moon"].map(|name| movie_named(library, name, cx));
    let set = MovieSet {
        id: MovieSetId::NEW,
        name: "Harbour Stories".to_owned(),
        sort_name: None,
        plot: None,
        ids: Vec::new(),
        locked: LockedFields::default(),
        movies: movies.to_vec(),
        files: Vec::new(),
    };
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let set =
        cx.foreground_executor.block_test(app.save_movie_set(set.clone(), set, mm_app::Files::Write)).unwrap().item.id;

    go(&workspace, Route::Sets(library), cx);
    wait_for("PushButton look-up", cx);
    assert!(cx.debug_bounds("hole-first").is_none());
    click("PushButton look-up", cx);
    wait_for_answer(cx, mm_app::App::set_lists, |lists| !lists.is_empty());
    // The page looks again some time after the change.
    cx.executor().advance_clock(Duration::from_secs(2));
    wait_for("hole-first", cx);

    go(&workspace, Route::Set(library, set), cx);
    wait_for("hole-someday", cx);
    let order = |cx: &mut VisualTestContext| {
        let mut places = ["hole-first", "set-movie-0", "set-movie-1", "hole-last", "hole-someday"]
            .map(|selector| (cx.debug_bounds(selector).expect(selector).left(), selector));
        places.sort_by_key(|(left, _)| *left);
        places.map(|(_, selector)| selector)
    };
    let expected = ["hole-first", "set-movie-0", "set-movie-1", "hole-last", "hole-someday"];
    assert_eq!(order(cx), expected);
    click("PushButton later-0", cx);
    let turned = [movies[1], movies[0]];
    wait_for_answer(cx, mm_app::App::movie_sets, |sets| sets[0].movies == turned);
    assert_eq!(order(cx), expected);
}
