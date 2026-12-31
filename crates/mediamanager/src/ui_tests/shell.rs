use gpui_kit::{TestAppContext, VisualTestContext};

use super::harness::{start, start_accessible};
use super::movie::go;
use crate::app::backend::has_ended;
use crate::app::demo::link::Link;
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::ui::theme::theme;

#[gpui_kit::test]
fn the_main_window_opens_and_closes(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies", cx);
    assert!(cx.debug_bounds("rail").is_some());

    cx.simulate_keystrokes("cmd-w");
    assert_eq!(cx.windows().len(), 0);
}

#[gpui_kit::test]
fn every_page_opens_and_leads_back(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    let home = workspace.read_with(cx, |workspace, _| workspace.route().clone());
    for link in [
        "movie/movies-9",
        "show/series-3",
        "sets/movies",
        "match/movies",
        "edit/movies-1",
        "artwork/movies-1",
        "rename/movies",
        "history",
        "log",
    ] {
        let route = crate::app::demo::link::Link::parse(link).route;
        workspace.update_in(cx, |workspace, window, cx| workspace.go(route.clone(), window, cx));
        cx.run_until_parked();
        assert_eq!(workspace.read_with(cx, |workspace, _| workspace.route().clone()), route);
        cx.simulate_keystrokes("escape");
        assert_eq!(workspace.read_with(cx, |workspace, _| workspace.route().clone()), home, "{link}");
    }
}

#[gpui_kit::test]
fn shortcuts_open_libraries_and_the_settings_window(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    cx.simulate_keystrokes("cmd-2");
    let route = workspace.read_with(cx, |workspace, _| workspace.route().clone());
    assert_eq!(route, Route::library(crate::app::demo::SERIES));

    cx.simulate_keystrokes("cmd-,");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2);
    cx.simulate_keystrokes("cmd-,");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2, "one settings window only");
}

#[gpui_kit::test]
fn the_palette_finds_a_title_and_opens_it(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    cx.simulate_keystrokes("cmd-k");
    cx.simulate_input("lantern country");
    cx.simulate_keystrokes("enter");
    let route = workspace.read_with(cx, |workspace, _| workspace.route().clone());
    assert!(matches!(route, Route::Movie(_)), "{route:?}");

    cx.simulate_keystrokes("escape");
    let route = workspace.read_with(cx, |workspace, _| workspace.route().clone());
    assert!(matches!(route, Route::Library { .. }), "the page has the focus again");
}

#[gpui_kit::test]
fn theme_and_language_change_at_once(cx: &mut TestAppContext) {
    use crate::app::actions::{SetLanguage, SetTheme, SwitchMode};
    let (_, cx) = start("lib/movies", cx);
    let look = |cx: &mut VisualTestContext| cx.update(|_, cx| (theme(cx).name, theme(cx).dark));
    assert_eq!(look(cx), ("depot", false));
    cx.dispatch_action(SetTheme("vorspann"));
    cx.dispatch_action(SwitchMode);
    assert_eq!(look(cx), ("vorspann", true));

    cx.dispatch_action(SetLanguage(mm_domain::settings::UiLanguage::German));
    assert_eq!(t("common.back"), "Zurück");
    cx.dispatch_action(SetLanguage(mm_domain::settings::UiLanguage::English));
}

#[gpui_kit::test]
fn a_running_job_leaves_an_open_menu_alone(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies", cx);
    let content = |cx: &mut VisualTestContext| cx.update(|_, cx| crate::app::actions::menu_content(cx));
    let before = content(cx);
    cx.update(|_, cx| LibraryData::update(cx, |data| data.set_jobs(Vec::new())));
    assert_eq!(content(cx), before);
    cx.update(|_, cx| {
        LibraryData::update(cx, |data| {
            let mut libraries = data.libraries().to_vec();
            libraries[0].name = "Films".to_owned();
            data.set_libraries(libraries);
        });
    });
    assert_eq!(content(cx).0[0], "Films");
}

#[gpui_kit::test]
fn activity_opens_from_the_title_bar(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies?open=activity", cx);
    cx.dispatch_action(crate::app::actions::ToggleActivity);
    assert!(cx.debug_bounds("activity").is_some());

    let ended = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| LibraryData::global(cx).jobs().iter().filter(|job| has_ended(job)).count())
    };
    assert!(ended(cx) > 0);
    let left = cx.update(|_, cx| LibraryData::global(cx).jobs().len()) - ended(cx);
    super::movie::click("PushButton clear-jobs", cx);
    assert_eq!((ended(cx), cx.update(|_, cx| LibraryData::global(cx).jobs().len())), (0, left));
    assert!(cx.debug_bounds("PushButton clear-jobs").is_none());
}

#[gpui_kit::test]
fn without_libraries_the_first_run_shows(cx: &mut TestAppContext) {
    let (_, cx) = start("welcome", cx);
    assert!(cx.debug_bounds("first-run").is_some());
    assert!(cx.debug_bounds("rail").is_none());
}

#[gpui_kit::test]
fn a_screen_reader_hears_a_name_on_every_page(cx: &mut TestAppContext) {
    let (workspace, cx) = start_accessible("lib/movies", cx);
    cx.simulate_accessibility_activation();
    let pages = [
        "lib/movies",
        "lib/series",
        "movie/movies-9",
        "show/series-3",
        "album/music-7",
        "artist/music-1",
        "tags/music-7",
        "match/movies",
        "rename/movies",
        "history",
        "sets/movies",
        "set/movies/1",
        "edit/movies-9",
        "artwork/movies-9",
        "storage",
        "duplicates",
        "cleanup",
        "log",
        "welcome",
    ];
    for page in pages {
        go(&workspace, Link::parse(page).route, cx);
        cx.run_until_parked();
        let tree = cx.update(|window, _| window.debug_a11y_tree_json()).unwrap();
        let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
        let focused = &tree["nodes"][tree["gpui_focus"].as_str().unwrap_or_default()]["aria"];
        // The edit page starts in its first field.
        let is_named = focused["label"].as_str().is_some_and(|name| !name.is_empty());
        assert!(is_named || focused["role"] == "TextInput", "{page}: {focused}");
    }
}
