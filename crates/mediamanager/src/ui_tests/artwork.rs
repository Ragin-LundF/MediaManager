//! Choosing images.

use std::fs;
use std::time::Duration;

use gpui_kit::{Modifiers, TestAppContext, point, px};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::ItemRef;

use super::harness::{start, wait};
use super::movie::{click, go, movie_named, route, wait_for};
use super::providers::matching_library;
use crate::app::backend::Backend;
use crate::app::demo::link::Link;
use crate::app::route::Route;

#[gpui_kit::test]
fn arrows_choose_and_space_shows_it_big(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    go(&workspace, Link::parse("movie/movies-9").route, cx);
    go(&workspace, Link::parse("artwork/movies-9").route, cx);
    assert!(cx.debug_bounds("artwork-Poster-0").is_some());
    cx.simulate_keystrokes("right down");
    cx.run_until_parked();
    assert!(cx.debug_bounds("artwork-Poster-6").is_some(), "the same column of the next language");
    cx.simulate_keystrokes("space left");
    cx.run_until_parked();
    assert!(cx.debug_bounds("preview-image").is_some() && cx.debug_bounds("artwork-Poster-5").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("preview-image").is_none());
    assert!(matches!(route(&workspace, cx), Route::Artwork(..)), "escape closes only the preview");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(matches!(route(&workspace, cx), Route::Movie(_)));
}

#[gpui_kit::test]
fn the_image_in_use_is_marked_and_not_offered_again(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    go(&workspace, Link::parse("artwork/movies-9").route, cx);
    wait_for("image-now", cx);
    assert!(cx.debug_bounds("PushButton primary").is_none());
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert!(cx.debug_bounds("PushButton primary").is_some());
}

#[gpui_kit::test]
fn seasons_and_episodes_have_images_too(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/series", cx);
    let Route::Show(show) = Link::parse("show/series-1").route else { panic!("a show") };
    let detail = cx.update(|_, cx| crate::app::backend::show(show, cx));
    let detail = cx.foreground_executor.block_test(detail).unwrap().unwrap();
    let rows = cx.update(|_, cx| crate::app::demo::tv::episodes(show, cx));
    let season = ItemRef::Season(detail.seasons.last().unwrap().id);
    let episode = ItemRef::Episode(rows.iter().find(|row| row.has_video()).unwrap().id);
    go(&workspace, Route::Artwork(season, ArtworkKind::Poster), cx);
    assert!(cx.debug_bounds("image-0").is_some());
    go(&workspace, Route::Artwork(episode, ArtworkKind::Thumb), cx);
    assert!(cx.debug_bounds("image-0").is_some());
}

#[gpui_kit::test]
fn an_image_is_saved_replaced_and_removed(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, _, cx) = matching_library(temp.path(), &["Salt Road (1998)"], cx);
    let id = movie_named(library, "Salt Road", cx);
    let item = ItemRef::Movie(id);
    let poster = temp.path().join("Films/Salt Road (1998)/poster.jpg");
    let content = || fs::read_to_string(&poster).unwrap_or_default();

    let page = Route::Artwork(item, ArtworkKind::Poster);
    go(&workspace, Route::Movie(id), cx);
    go(&workspace, page.clone(), cx);
    wait_for("PushButton match", cx);
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let found = cx.foreground_executor.block_test(app.suggestions(item)).unwrap();
    let applied = app.apply_match(item, found[0].id.clone(), mm_app::ScrapeOptions::default());
    cx.foreground_executor.block_test(applied).unwrap();
    go(&workspace, Route::Movie(id), cx);

    go(&workspace, page.clone(), cx);
    wait_for("image-1", cx);
    cx.simulate_keystrokes("right enter");
    wait(cx, "saved", |_, _| content().ends_with("/1.jpg"));
    let shown = workspace.clone();
    wait(cx, "back on the movie", move |_, cx| *shown.read(cx).route() == Route::Movie(id));

    go(&workspace, page, cx);
    wait_for("PushButton remove", cx);
    click("PushButton remove", cx);
    let question = cx.debug_bounds("dialog-0").expect("the question");
    cx.simulate_click(question.bottom_right() - point(px(40.), px(30.)), Modifiers::default());
    wait(cx, "removed", |_, _| !poster.exists());

    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    click("PushButton own-image", cx);
    cx.simulate_input("poster.jpg");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("artwork-own").is_none(), "that is no link");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("https://images.test/own.jpg");
    cx.simulate_keystrokes("enter");
    wait_for("artwork-own", cx);
    cx.simulate_keystrokes("enter");
    wait(cx, "the own image is saved", |_, _| content().ends_with("/own.jpg"));
}
