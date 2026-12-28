//! Saved views, actions for the selection in the command palette, and exported lists.

use std::time::Duration;

use gpui_kit::component::WindowExt;
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use mm_domain::ids::ItemRef;
use mm_domain::jobs::JobKind;

use super::harness::{start, wait};
use super::movie::{click, go, movie_named, real_library, route, titles, wait_for};
use crate::app::actions::ExportList;
use crate::app::arrange::Filter;
use crate::app::backend::has_ended;
use crate::app::commands::{Command, run};
use crate::app::criteria::Criterion;
use crate::app::demo::{MOVIES, SERIES};
use crate::app::field::Field;
use crate::app::library_data::LibraryData;
use crate::app::library_look::{Looks, Order};
use crate::app::route::{Route, Show};
use crate::app::saved_views::{SavedView, SavedViews};
use crate::ui::shell::Workspace;

fn counts(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (usize, usize) {
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, cx| workspace.library_view(MOVIES).read(cx).counts())
}

/// Lets a dialog move in or away.
fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// Picks the first entry that the palette finds for `text`.
fn command(text: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("cmd-k");
    settle(cx);
    cx.simulate_input(text);
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    settle(cx);
}

fn names(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| SavedViews::of(MOVIES, cx).iter().map(|view| view.name.clone()).collect())
}

#[gpui_kit::test]
fn a_view_is_saved_and_comes_back_from_the_palette(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies?q=the&gap=poster", cx);
    let order = Order { by: Field::Rating, reversed: true };
    cx.update(|_, cx| Looks::change(MOVIES, cx, |look| look.order = order));
    let shown = counts(&workspace, cx).0;
    assert!(shown > 0 && shown < 5214);

    command("save this", cx);
    assert!(cx.debug_bounds("name-view").is_some());
    cx.simulate_keystrokes("enter");
    assert!(cx.debug_bounds("name-view").is_some(), "a view needs a name");
    cx.simulate_input("Zebra list");
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert!(cx.debug_bounds("name-view").is_none());
    assert_eq!(names(cx), ["Zebra list"]);
    assert_eq!(cx.update(|_, cx| SavedViews::of(SERIES, cx).len()), 0, "every library has its own");

    cx.simulate_keystrokes("escape escape");
    cx.update(|_, cx| Looks::change(MOVIES, cx, |look| look.order = Order::default()));
    assert_eq!(counts(&workspace, cx).0, 5214);
    go(&workspace, Route::Sets(MOVIES), cx);
    command("zebra", cx);
    assert!(matches!(route(&workspace, cx), Route::Library { id: MOVIES, .. }));
    assert_eq!(counts(&workspace, cx).0, shown);
    assert_eq!(cx.update(|_, cx| Looks::of(MOVIES, cx).order), order);
}

#[gpui_kit::test]
fn a_view_of_something_that_is_gone_shows_nothing_and_can_be_cleared(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    let gone = Criterion::Genre("Nobody has this".to_owned());
    let filter = Filter { criteria: vec![gone], ..Filter::default() };
    let view = SavedView { name: "Gone".to_owned(), filter, order: Order::default() };
    cx.update(|_, cx| SavedViews::save(MOVIES, view, None, cx));
    command("gone", cx);
    assert_eq!(counts(&workspace, cx).0, 0);
    cx.simulate_keystrokes("escape");
    assert_eq!(counts(&workspace, cx).0, 5214);
}

#[gpui_kit::test]
fn the_menu_renames_and_deletes_the_view_on_the_page(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies?q=the", cx);
    let menu = |keys: &str, cx: &mut VisualTestContext| {
        click("views", cx);
        cx.simulate_keystrokes(keys);
        settle(cx);
    };
    // Nothing is saved yet: the first entry saves.
    menu("down enter", cx);
    cx.simulate_input("One");
    cx.simulate_keystrokes("enter");
    settle(cx);
    // The view, save, rename, delete, export.
    menu("down down down enter", cx);
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("Two");
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(names(cx), ["Two"]);

    // The same name in other letters replaces it.
    command("save this", cx);
    cx.simulate_input("two");
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(names(cx), ["two"]);

    menu("down down down down enter", cx);
    assert_eq!(names(cx), Vec::<String>::new());
    click("undo-toast", cx);
    assert_eq!(names(cx), ["two"]);
}

#[gpui_kit::test]
fn the_palette_offers_what_can_be_done_with_the_selection(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    cx.simulate_keystrokes("x shift-right");
    assert_eq!(counts(&workspace, cx).1, 2);
    command("edit", cx);
    let Route::EditMany(MOVIES, items) = route(&workspace, cx) else { panic!("{:?}", route(&workspace, cx)) };
    assert_eq!(items.len(), 2);
    wait_for("field-genres", cx);
}

#[gpui_kit::test]
fn a_list_goes_where_the_user_wants_it(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = real_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    go(&workspace, Route::library(library), cx);
    let export = |cx: &mut VisualTestContext| {
        cx.dispatch_action(ExportList);
        settle(cx);
        assert!(cx.debug_bounds("export").is_some());
        click("PushButton export-place", cx);
        settle(cx);
    };
    let first = cx.update(|_, cx| titles(library, cx)[0].clone());
    cx.simulate_keystrokes("x");
    export(cx);
    assert!(cx.did_prompt_for_new_path());
    let page = temp.path().join("list.html");
    cx.simulate_new_path_selection(|_| Some(page.clone()));
    let written = page.clone();
    wait(cx, "the page is there", move |_, _| written.exists());
    let page = std::fs::read_to_string(page).unwrap();
    assert_eq!(page.matches("<tr><th scope=\"row\">").count(), 1);
    assert!(page.contains(&format!("<b>{}</b>", first.name())), "{page}");

    // Cancelled in the save dialog: nothing happens.
    settle(cx);
    export(cx);
    cx.simulate_new_path_selection(|_| None);
    settle(cx);
    let mut left: Vec<_> = std::fs::read_dir(temp.path()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, ["Films", "data", "list.html"]);
}

#[gpui_kit::test]
fn a_list_holds_what_was_chosen_in_the_order_of_the_page(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let names = ["Salt Road (1998)", "Tin Moon (2003)", "Blue Hour (1957)", "Tall Barn (1960)"];
    let (workspace, library, cx) = real_library(temp.path(), &names, cx);
    let hidden = ItemRef::Movie(movie_named(library, "Tall Barn", cx));
    cx.update(|window, cx| run(Command::Hide(vec![hidden], true), window, cx));
    wait(cx, "one is hidden", move |_, cx| LibraryData::global(cx).shelf(library).unwrap().count() == 3);
    let show = Show { text: "t".to_owned(), ..Show::default() };
    go(&workspace, Route::Library { id: library, show: Some(show) }, cx);
    cx.update(|_, cx| Looks::change(library, cx, |look| look.order = Order { by: Field::Title, reversed: true }));
    // Its message must not be taken for the answer to an export.
    wait(cx, "the videos were looked at", |_, cx| {
        let jobs = LibraryData::global(cx).jobs();
        jobs.iter().any(|job| job.progress.kind == JobKind::Probe && has_ended(job))
    });
    cx.update(WindowExt::clear_notifications);
    settle(cx);

    let export = |scope: &'static str, file: &str, cx: &mut VisualTestContext| {
        cx.dispatch_action(ExportList);
        settle(cx);
        click(scope, cx);
        click("export-format-2", cx);
        click("PushButton export-place", cx);
        settle(cx);
        let target = temp.path().join(file);
        cx.simulate_new_path_selection(|_| Some(target.clone()));
        wait(cx, "an answer", |window, cx| {
            window.refresh();
            !window.notifications(cx).is_empty()
        });
        let titles =
            std::fs::read(&target).map(|list| serde_json::from_slice::<Vec<serde_json::Value>>(&list).unwrap());
        cx.update(WindowExt::clear_notifications);
        settle(cx);
        titles.map(|titles| titles.iter().map(|title| title["title"].as_str().unwrap().to_owned()).collect::<Vec<_>>())
    };
    assert_eq!(export("export-scope-0", "shown.json", cx).unwrap(), ["Tin Moon", "Salt Road"]);
    assert_eq!(export("export-scope-1", "all.json", cx).unwrap(), ["Tin Moon", "Salt Road", "Blue Hour"]);
    // The message comes, but no file.
    assert!(export("export-scope-1", "nowhere/all.json", cx).is_err());
}
