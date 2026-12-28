//! The rename pages on a real library in a temporary folder, and the problems in the activity.

use std::fs;
use std::path::Path;
use std::time::Duration;

use gpui_kit::{BorrowAppContext as _, Modifiers, TestAppContext, VisualTestContext};

use super::harness::{start, start_real, wait};
use crate::app::actions::{AddLibrary, ShowRename, ToggleActivity};
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::settings_model::SettingsModel;

/// Every file below `folder`, sorted.
fn files(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut open = vec![folder.to_owned()];
    while let Some(next) = open.pop() {
        // A job may have just moved the folder away; whoever waits for the end looks again.
        let Ok(entries) = fs::read_dir(next) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                open.push(path);
            } else {
                found.push(path.strip_prefix(folder).unwrap().to_string_lossy().into_owned());
            }
        }
    }
    found.sort();
    found
}

#[track_caller]
fn appears(cx: &mut VisualTestContext, selector: &'static str) {
    for _ in 0..1000 {
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
        if cx.debug_bounds(selector).is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never appeared: {selector}");
}

#[track_caller]
fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).unwrap_or_else(|| panic!("not on screen: {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_preview_renames_what_it_shows_and_undo_takes_it_back(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let films = temp.path().join("Films");
    for path in [
        "heat.1995/heat.mkv",
        "heat.1995/heat.de.srt",
        "up.2009/up.mkv",
        // The name it wants is taken by another movie.
        "ran.1985/ran.mkv",
        "Ran (1985)/Ran (1985).mkv",
    ] {
        let path = films.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"not a video").unwrap();
    }
    let before = files(&films);
    let (_, cx) = start_real(&temp.path().join("data"), cx);
    cx.dispatch_action(AddLibrary);
    cx.run_until_parked();
    let folder = films.clone();
    cx.simulate_path_prompt_response(move |_| Some(vec![folder]));
    cx.run_until_parked();
    cx.simulate_prompt_answer("Movies");
    wait(cx, "the movies are on the shelf", |_, cx| {
        let data = LibraryData::global(cx);
        data.libraries().first().and_then(|library| data.shelf(library.id)).is_some_and(|shelf| shelf.titles.len() == 4)
    });

    cx.dispatch_action(ShowRename);
    appears(cx, "PushButton apply-rename");
    assert!(cx.debug_bounds("reason 0").is_some(), "the conflict comes first, with its reason");
    // Take out the last title, "up".
    click(cx, "take 2");
    cx.simulate_keystrokes("enter");
    assert_eq!(files(&films), before, "Enter alone never renames");
    cx.simulate_keystrokes("cmd-enter");
    appears(cx, "PushButton undo-rename");
    assert_eq!(
        files(&films),
        [
            "Ran (1985)/Ran (1985).mkv",
            "heat (1995)/heat (1995).de.srt",
            "heat (1995)/heat (1995).mkv",
            "ran.1985/ran.mkv",
            "up.2009/up.mkv",
        ]
    );

    click(cx, "PushButton undo-rename");
    appears(cx, "history-page");
    wait(cx, "the old names are back", |_, _| files(&films) == before);
}

#[gpui_kit::test]
fn a_problem_in_the_activity_leads_to_its_title(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    cx.dispatch_action(ToggleActivity);
    cx.run_until_parked();
    click(cx, "PushButton problem-3000");
    let route = workspace.read_with(cx, |workspace, _| workspace.route().clone());
    assert!(matches!(route, Route::Show(_)), "{route:?}");
}

#[gpui_kit::test]
fn a_past_run_opens_and_escape_returns_to_the_history(cx: &mut TestAppContext) {
    let (workspace, cx) = start("history", cx);
    click(cx, "run 4");
    appears(cx, "opened-run");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("opened-run").is_none() && cx.debug_bounds("run 4").is_some());
    let route = workspace.read_with(cx, |workspace, _| workspace.route().clone());
    assert!(matches!(route, Route::RenameHistory), "{route:?}");
}

#[gpui_kit::test]
fn files_for_the_trash_are_listed_and_always_asked_about(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let films = temp.path().join("Films");
    fs::create_dir_all(films.join("heat.1995")).unwrap();
    for name in ["heat.mkv", "heat.txt"] {
        fs::write(films.join("heat.1995").join(name), b"not a video").unwrap();
    }
    let before = files(&films);
    let (_, cx) = start_real(&temp.path().join("data"), cx);
    cx.update(|_, cx| {
        cx.update_global::<SettingsModel, _>(|settings, _| {
            settings.0.ask_before_writing = false;
            settings.0.default_profile.templates.unwanted_files = vec!["*.txt".to_owned()];
        });
    });
    cx.dispatch_action(AddLibrary);
    cx.run_until_parked();
    let folder = films.clone();
    cx.simulate_path_prompt_response(move |_| Some(vec![folder]));
    cx.run_until_parked();
    cx.simulate_prompt_answer("Movies");
    wait(cx, "the movie is on the shelf", |_, cx| {
        let data = LibraryData::global(cx);
        data.libraries().first().and_then(|library| data.shelf(library.id)).is_some_and(|shelf| shelf.titles.len() == 1)
    });

    cx.dispatch_action(ShowRename);
    appears(cx, "trash 0 0");
    assert!(cx.debug_bounds("change 0 2").is_none(), "only the folder and the video get a new name");
    cx.simulate_keystrokes("cmd-enter");
    appears(cx, "confirm-text");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(files(&films), before);
}
