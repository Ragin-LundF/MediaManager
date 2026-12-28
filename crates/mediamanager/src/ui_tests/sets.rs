//! Movie sets on a real library.

use gpui_kit::TestAppContext;
use mm_domain::ids::{ItemRef, LibraryId, MovieSetId};

use super::harness::{start, wait};
use super::movie::{click, go, movie_named, real_library, route, titles, wait_for};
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
