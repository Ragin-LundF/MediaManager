//! Versions, duplicates and the columns of the table.

use std::fs;

use gpui_kit::{Modifiers, MouseButton, Point, TestAppContext, VisualTestContext, point, px};
use mm_domain::ids::ItemRef;
use mm_domain::movies::Movie;

use super::confirm::{is_there, settle};
use super::harness::{start, start_real, wait};
use super::movie::{go, movie_named, stored, wait_for};
use super::providers::matching_library;
use crate::app::backend::{self, Backend};
use crate::app::columns::Columns;
use crate::app::demo::{MOVIES, SERIES};
use crate::app::field::Field;
use crate::app::library_data::LibraryData;
use crate::app::library_look::Looks;
use crate::app::listing::Listing;
use crate::app::route::Route;
use crate::app::settings_model::SettingsModel;
use crate::app::title::Title;

fn listing(library: mm_domain::ids::LibraryId, cx: &gpui_kit::App) -> Listing {
    Listing::of(LibraryData::global(cx).library(library).unwrap().kind, false)
}

fn columns(library: mm_domain::ids::LibraryId, cx: &mut VisualTestContext) -> Columns {
    cx.update(|_, cx| Looks::columns(library, listing(library, cx), cx))
}

fn at(selector: &'static str, cx: &mut VisualTestContext) -> Point<gpui_kit::Pixels> {
    cx.run_until_parked();
    cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not on screen")).center()
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let place = at(selector, cx);
    cx.simulate_click(place, Modifiers::none());
    cx.run_until_parked();
}

fn drag(from: Point<gpui_kit::Pixels>, to: Point<gpui_kit::Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    for step in [0.3, 0.6, 1.] {
        let place = from + point((to.x - from.x) * step, (to.y - from.y) * step);
        cx.simulate_mouse_move(place, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

#[gpui_kit::test]
fn columns_are_pulled_and_moved_for_all_libraries_of_a_kind(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies?layout=table", cx);
    let first = columns(MOVIES, cx);
    assert_eq!(first, Columns::first(Listing::Movies));

    let edge = at("edge-Year", cx);
    drag(edge, edge + point(px(60.), px(0.)), cx);
    let width = columns(MOVIES, cx).width(Field::Year).unwrap();
    assert!((width - 116.).abs() < 5., "{width}");
    let pulled = at("edge-Year", cx) - edge;
    assert!((f32::from(pulled.x) - 60.).abs() < 5., "the edge stays below the mouse: {pulled:?}");
    assert_eq!(cx.update(|_, cx| Looks::of(MOVIES, cx).order.by), Field::Added, "pulling does not sort");

    let (year, rating) = (at("sort-Year", cx), at("sort-Rating", cx));
    drag(year, rating, cx);
    let moved = [Field::Runtime, Field::Resolution, Field::Rating, Field::Year];
    assert_eq!(columns(MOVIES, cx).shown[..4], moved);

    // The header has the focus after the click that sorts.
    click("sort-Year", cx);
    cx.simulate_keystrokes("alt-left");
    assert_eq!(columns(MOVIES, cx).shown[2..4], [Field::Year, Field::Rating]);
    cx.simulate_keystrokes("alt-shift-right");
    assert_eq!(columns(MOVIES, cx).width(Field::Year), Some(width + 24.));
    assert_eq!(columns(SERIES, cx), Columns::first(Listing::Tv));

    let documentaries = cx.update(|_, cx| LibraryData::global(cx).libraries()[3].id);
    assert_eq!(columns(documentaries, cx), columns(MOVIES, cx));
    cx.update(|_, cx| Looks::reset_columns(Listing::Movies, cx));
    assert_eq!(columns(MOVIES, cx), first);
}

#[gpui_kit::test]
fn a_header_has_its_own_menu(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies?layout=table", cx);
    let place = at("sort-Year", cx);
    cx.simulate_mouse_down(place, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(place, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    // "Move left" is off for the first column, so the first entry moves it to the right.
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(columns(MOVIES, cx).shown[..2], [Field::Runtime, Field::Year]);
    assert_eq!(workspace.read_with(cx, |workspace, cx| workspace.library_view(MOVIES).read(cx).counts().1), 0);
}

#[gpui_kit::test]
fn copies_stand_next_to_each_other_and_nothing_is_picked(cx: &mut TestAppContext) {
    let (workspace, cx) = start("duplicates", cx);
    cx.run_until_parked();
    let groups = cx.update(|_, cx| crate::app::demo::movie::duplicates(cx).movies);
    let bounds = groups[0].iter().map(|movie| {
        cx.debug_bounds(format!("copy-{}", movie.id.0).leak()).unwrap_or_else(|| panic!("no card for {:?}", movie.id))
    });
    let bounds: Vec<_> = bounds.collect();
    assert!(bounds[0].right() < bounds[1].left() && bounds[0].top() == bounds[1].top(), "{bounds:?}");
    let many = groups[1].iter().filter_map(|movie| cx.debug_bounds(format!("copy-{}", movie.id.0).leak()));
    let many: Vec<_> = many.collect();
    assert!(many.len() == 4 && many.iter().all(|card| card.right() < px(1440.)), "{many:?}");
    assert!(many[3].top() > many[0].top(), "the fourth starts a new row: {many:?}");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(matches!(workspace.read_with(cx, |workspace, _| workspace.route().clone()), Route::Library { .. }));
}

#[gpui_kit::test]
fn a_version_is_split_off_and_merged_again(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("Films/Salt Road (1998)");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("Salt Road (1998) - 1080p.mkv"), "a").unwrap();
    fs::write(folder.join("Salt Road (1998) - 2160p.mkv"), "bb").unwrap();
    let (_, cx) = start_real(&temp.path().join("data"), cx);
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let library = mm_domain::library::Library {
        id: mm_domain::ids::LibraryId::NEW,
        name: "Films".to_owned(),
        kind: mm_domain::library::LibraryKind::Movies,
        color: "red".to_owned(),
        icon: "film".to_owned(),
        roots: vec![mm_domain::library::LibraryRoot {
            id: mm_domain::ids::RootId::NEW,
            path: temp.path().join("Films"),
        }],
        metadata_language: "en".to_owned(),
        set_info_folder: None,
        profile: None,
        rename_profile: None,
    };
    let library = cx.foreground_executor.block_test(app.save_library(library)).unwrap();
    app.start_scan(library);
    let titles = move |cx: &gpui_kit::App| LibraryData::global(cx).shelf(library).map_or(0, |shelf| shelf.titles.len());
    wait(cx, "the movie arrives", move |_, cx| titles(cx) == 1);
    let items = |cx: &gpui_kit::App| -> Vec<ItemRef> {
        LibraryData::global(cx).shelf(library).unwrap().titles.iter().map(Title::item).collect()
    };
    let ItemRef::Movie(id) = cx.update(|_, cx| items(cx))[0] else { panic!("no movie") };
    let load = |cx: &mut VisualTestContext| -> Movie {
        let movie = cx.update(|_, cx| backend::movie(id, cx));
        cx.foreground_executor.block_test(movie).unwrap().unwrap()
    };

    let movie = load(cx);
    cx.update(|window, cx| crate::ui::versions::edit(library, &movie, window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("versions-list").is_some());
    click("PushButton split-1", cx);
    wait(cx, "two movies", move |_, cx| titles(cx) == 2);
    assert!(cx.debug_bounds("versions-list").is_none());

    let both = cx.update(|_, cx| items(cx));
    cx.update(|window, cx| crate::ui::versions::merge_items(library, &both, window, cx));
    wait_for("merge-list", cx);
    cx.simulate_keystrokes("enter");
    wait(cx, "one movie again", move |_, cx| titles(cx) == 1);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2, "no file was touched");
}

#[gpui_kit::test]
fn one_version_goes_to_the_trash_after_a_question(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("Films/Salt Road (1998)");
    fs::create_dir_all(&folder).unwrap();
    let small = ["Salt Road (1998).720p.mkv", "Salt Road (1998).720p.srt"].map(|name| folder.join(name));
    for file in &small {
        fs::write(file, "small").unwrap();
    }
    let (workspace, library, _, cx) = matching_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    let id = movie_named(library, "Salt Road", cx);
    let is_small = |file: &&mm_domain::files::MediaFile| file.path.ends_with("Salt Road (1998).720p.mkv");
    let video = stored(id, cx).files.iter().find(is_small).unwrap().id;
    let button: &'static str = format!("PushButton trash-version-{}", video.0).leak();

    go(&workspace, Route::Duplicates, cx);
    wait_for(button, cx);
    assert!(is_there("section-Versions", cx) && !is_there("section-Movies", cx) && !is_there("section-Episodes", cx));
    // Not even those who want no questions lose a file without one.
    click(button, cx);
    wait_for("PushButton confirm-write", cx);
    assert!(!is_there("confirm-may-delete", cx), "there is a trash, or the file stays");
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(small.iter().all(|file| file.exists()));

    cx.update(|_, cx| cx.global_mut::<SettingsModel>().0.delete_without_trash = true);
    click(button, cx);
    wait_for("confirm-may-delete", cx);
    cx.simulate_keystrokes("enter");
    let gone = small.clone();
    wait(cx, "both are gone", move |_, _| gone.iter().all(|file| !file.exists()));
    settle(cx);
    wait_for("empty", cx);
    assert!(small.iter().all(|file| !file.exists()));
    assert!(folder.join("Salt Road (1998).mkv").exists());
    settle(cx);

    // The last video has no such button.
    go(&workspace, Route::Movie(id), cx);
    wait_for("PushButton copy-title", cx);
    assert_eq!(stored(id, cx).files.len(), 1);
    assert!(!is_there("PushButton trash-version-0", cx));
}
