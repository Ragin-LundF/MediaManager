//! The titles of a library by folder.

use std::fs;
use std::path::Path;

use gpui_kit::{App, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, Window};
use mm_domain::ids::{ItemRef, RootId};
use mm_domain::library::LibraryRoot;

use super::harness::{start, wait};
use super::movie::{click, go, movie_named, real_library, route, titles};
use crate::app::actions::Back;
use crate::app::backend::Backend;
use crate::app::commands::{Command, run};
use crate::app::demo::MOVIES;
use crate::app::field::Field;
use crate::app::library_data::{LibraryData, Shelf};
use crate::app::library_look::{Layout, Looks, Order};
use crate::app::logbook::Logbook;
use crate::app::route::{Route, Show};
use crate::app::title::Gap;
use crate::ui::shell::Workspace;

const TOTAL: usize = 5214;
/// Every tenth title of the demo lies directly in the root.
const IN_ROOT: usize = 521;

/// Folders, listed titles, fitting titles and the open folder.
fn level(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (usize, usize, usize, String) {
    cx.run_until_parked();
    let (folders, listed, fitting, open) =
        workspace.read_with(cx, |workspace, cx| workspace.library_view(MOVIES).read(cx).level());
    (folders, listed, fitting, open.folder.display().to_string())
}

fn selected(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, cx| workspace.library_view(MOVIES).read(cx).counts().1)
}

fn show(text: &str, gap: Option<Gap>) -> Route {
    Route::Library { id: MOVIES, show: Some(Show { gap, text: text.to_owned(), ..Show::default() }) }
}

#[gpui_kit::test]
fn the_keyboard_goes_down_into_a_title_back_and_up_again(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies?layout=folders", cx);
    assert_eq!(level(&workspace, cx), (9, IN_ROOT, TOTAL, String::new()));
    // Adventure, Comedy, Crime. The first key shows the cursor.
    cx.simulate_keystrokes("right right right enter");
    let crime = level(&workspace, cx);
    assert_eq!((crime.0, crime.1 == crime.2, crime.3.as_str()), (0, true, "Crime"));
    assert!(cx.debug_bounds("folder-path-0").is_some());

    cx.simulate_keystrokes("right enter");
    cx.run_until_parked();
    assert!(matches!(route(&workspace, cx), Route::Movie(_) | Route::Match(..)));
    cx.dispatch_action(Back);
    cx.run_until_parked();
    assert!(matches!(route(&workspace, cx), Route::Library { .. }));
    assert_eq!(level(&workspace, cx), crime);

    cx.simulate_keystrokes("backspace");
    assert_eq!(level(&workspace, cx).3, "");
    cx.simulate_keystrokes("enter");
    assert_eq!(level(&workspace, cx), crime, "the cursor is on the folder that was left");
    cx.simulate_keystrokes("cmd-up");
    assert_eq!(level(&workspace, cx).3, "");
    cx.simulate_keystrokes("backspace");
    assert_eq!(level(&workspace, cx).3, "", "there is nothing above");

    click("folder-1", cx);
    assert_eq!(level(&workspace, cx).3, "Comedy");
    cx.simulate_keystrokes("v v v v");
    assert_eq!(level(&workspace, cx).3, "Comedy", "other layouts do not forget it");
    click("folder-path-0", cx);
    assert_eq!(level(&workspace, cx).3, "");
}

#[gpui_kit::test]
fn search_and_filter_stay_in_the_open_folder(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies?layout=folders&sort=title&q=harbour", cx);
    let (folders, listed, fitting, _) = level(&workspace, cx);
    assert!(folders > 0 && listed == fitting && fitting < TOTAL, "a search lists every hit");
    assert!(cx.debug_bounds("letters").is_some());

    click("folder-0", cx);
    let inside = level(&workspace, cx);
    assert!(inside.2 > 0 && inside.2 < fitting);
    go(&workspace, show("", Some(Gap::Poster)), cx);
    let (_, _, posters, open) = level(&workspace, cx);
    assert!(posters > 0 && posters < 200 && open == inside.3);

    // Nothing fits here, but the way up is still there.
    go(&workspace, show("no title is called this", None), cx);
    assert_eq!(level(&workspace, cx), (0, 0, 0, open));
    assert!(cx.debug_bounds("empty").is_some());
    click("folder-path-0", cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(level(&workspace, cx), (9, IN_ROOT, TOTAL, String::new()));
}

#[gpui_kit::test]
fn a_selection_holds_only_what_lies_in_the_open_folder(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies?layout=folders", cx);
    cx.simulate_keystrokes("cmd-a");
    assert_eq!(selected(&workspace, cx), IN_ROOT, "not what the folders hide");
    cx.simulate_keystrokes("escape");

    let at = cx.debug_bounds("folder-1").unwrap().center();
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    cx.simulate_keystrokes("down enter");
    let in_comedy = selected(&workspace, cx);
    assert!(in_comedy > 100);
    click("folder-1", cx);
    let comedy = level(&workspace, cx);
    assert_eq!((comedy.1, comedy.3.as_str()), (in_comedy, "Comedy"));
    assert_eq!(selected(&workspace, cx), in_comedy);
    cx.simulate_keystrokes("backspace");
    assert_eq!(selected(&workspace, cx), in_comedy);
    click("folder-0", cx);
    assert_eq!(selected(&workspace, cx), 0);
}

#[gpui_kit::test]
fn a_selection_survives_the_folder_layout_and_grows_by_folders(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies?layout=folders", cx);
    click("folder-1", cx);
    let comedy = level(&workspace, cx).2;
    for key in ["v", "cmd-a", "v", "v", "v"] {
        cx.simulate_keystrokes(key);
        // The titles are sorted on a worker.
        cx.run_until_parked();
    }
    assert_eq!(selected(&workspace, cx), TOTAL, "the open folder gives way to one with all of them");
    assert_eq!(level(&workspace, cx).3, "");
    cx.simulate_keystrokes("escape");

    let with_cmd = |folder: &'static str, cx: &mut VisualTestContext| {
        let at = cx.debug_bounds(folder).unwrap().center();
        cx.simulate_click(at, Modifiers::command());
        selected(&workspace, cx)
    };
    assert_eq!(with_cmd("folder-1", cx), comedy);
    let both = with_cmd("folder-2", cx);
    assert!(both > comedy);
    assert_eq!(with_cmd("folder-1", cx), both - comedy);
    assert_eq!(level(&workspace, cx).3, "", "no folder was opened");
}

#[gpui_kit::test]
fn select_all_keeps_the_selection_where_only_folders_are(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies?layout=folders", cx);
    cx.update(|_, cx| {
        LibraryData::update(cx, |data| {
            let mut libraries = data.libraries().to_vec();
            libraries[0].roots.push(LibraryRoot { id: RootId(99), path: "/Volumes/Other/Movies".into() });
            data.set_libraries(libraries);
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("backspace");
    assert_eq!((level(&workspace, cx).0, level(&workspace, cx).1), (1, 0));
    let at = cx.debug_bounds("folder-0").unwrap().center();
    cx.simulate_click(at, Modifiers::command());
    cx.simulate_keystrokes("cmd-a");
    assert_eq!(selected(&workspace, cx), TOTAL);
}

#[gpui_kit::test]
fn the_path_line_leaves_the_cursor_on_the_folder(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies?layout=folders", cx);
    go(&workspace, show("", Some(Gap::Match)), cx);
    level(&workspace, cx);
    click("folder-1", cx);
    let open = level(&workspace, cx).3;
    click("folder-path-0", cx);
    assert_eq!(level(&workspace, cx).3, "");
    cx.simulate_keystrokes("enter");
    assert_eq!(level(&workspace, cx).3, open, "Enter opens the folder instead of matching everything");
}

#[gpui_kit::test]
fn a_search_without_a_hit_in_the_folder_covers_the_library(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies?layout=folders", cx);
    click("folder-1", cx);
    let name = cx.update(|_, cx| {
        let titles = &LibraryData::global(cx).shelf(MOVIES).unwrap().titles;
        let is_inside = |title: &&crate::app::title::Title| title.home().folder.starts_with("Comedy");
        let inside: Vec<_> = titles.iter().filter(is_inside).map(|title| title.name().to_owned()).collect();
        let mut others = titles.iter().filter(|title| !is_inside(title) && !title.is_hidden());
        others.find(|title| !inside.iter().any(|name| name.contains(title.name()))).unwrap().name().to_owned()
    });
    go(&workspace, show(&name, None), cx);
    let (_, listed, _, open) = level(&workspace, cx);
    assert!(listed > 0 && open.is_empty(), "{name}: {listed} in {open}");
}

#[gpui_kit::test]
fn a_folder_without_titles_gives_way_to_the_one_above(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies?layout=folders", cx);
    click("folder-1", cx);
    let count = level(&workspace, cx).2;
    let keep = |keeps: fn(&Path) -> bool, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            LibraryData::update(cx, |data| {
                let titles = data.shelf(MOVIES).unwrap().titles.iter();
                let titles = titles.filter(|title| keeps(&title.home().folder)).cloned().collect();
                data.set_shelf(MOVIES, Shelf::new(titles));
            });
        });
    };
    keep(|folder| !folder.starts_with("Drama"), cx);
    assert_eq!(level(&workspace, cx), (0, count, count, "Comedy".to_owned()));
    keep(|folder| !folder.starts_with("Comedy"), cx);
    assert_eq!((level(&workspace, cx).0, level(&workspace, cx).3), (7, String::new()));

    // A second root folder becomes a level, even while it is empty.
    cx.update(|_, cx| {
        LibraryData::update(cx, |data| {
            let mut libraries = data.libraries().to_vec();
            libraries[0].roots.push(LibraryRoot { id: RootId(99), path: "/Volumes/Other/Movies".into() });
            data.set_libraries(libraries);
        });
    });
    let (folders, listed, ..) = level(&workspace, cx);
    assert_eq!((folders, listed), (7, IN_ROOT), "the open folder stays");
    cx.simulate_keystrokes("backspace");
    let (folders, listed, ..) = level(&workspace, cx);
    assert_eq!((folders, listed), (1, 0));
}

#[gpui_kit::test]
fn the_levels_are_the_folders_that_the_scan_found(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = real_library(temp.path(), &["Salt Road (1998)"], cx);
    for video in [
        "Comedy/Tin Moon (2003).mkv",
        "Comedy/Blue Hour (1957).mkv",
        "Old/Drama/Tall Barn (1960)/Tall Barn (1960).mkv",
        "Old/Drama/Low Tide (1961)/VIDEO_TS/VIDEO_TS.IFO",
        "Night Ferry (1970).mkv",
    ] {
        let video = temp.path().join("Films").join(video);
        fs::create_dir_all(video.parent().unwrap()).unwrap();
        fs::write(video, b"not a video").unwrap();
    }
    cx.update(|_, cx| Backend::app(cx)).unwrap().start_scan(library);
    wait(cx, "all are there", move |_, cx| titles(library, cx).len() == 6);
    cx.update(|_, cx| {
        Looks::change(library, cx, |look| {
            (look.layout, look.order) = (Layout::Folders, Order { by: Field::Title, reversed: false });
        });
    });
    go(&workspace, Route::library(library), cx);
    let shape = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        let view = workspace.read_with(cx, |workspace, _| workspace.library_view(library).clone());
        let (folders, listed, fitting, open) = view.read_with(cx, |view, _| view.level());
        (folders, listed, fitting, open.folder.display().to_string())
    };
    // Comedy and Old; the first movie has a folder of its own.
    assert_eq!(shape(cx), (2, 2, 6, String::new()));
    click("folder-1", cx);
    assert_eq!(shape(cx), (1, 0, 2, "Old".to_owned()));
    click("folder-0", cx);
    assert_eq!(shape(cx), (0, 2, 2, "Old/Drama".to_owned()));
    click("folder-path-0", cx);
    click("folder-0", cx);
    assert_eq!(shape(cx), (0, 2, 2, "Comedy".to_owned()));
}

#[gpui_kit::test]
fn a_folder_is_scanned_again_from_its_menu(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = real_library(temp.path(), &["Salt Road (1998)"], cx);
    let add = |video: &str| {
        let video = temp.path().join("Films").join(video);
        fs::create_dir_all(video.parent().unwrap()).unwrap();
        fs::write(video, b"not a video").unwrap();
    };
    add("Comedy/Tin Moon (2003).mkv");
    add("Comedy/Blue Hour (1957).mkv");
    cx.update(|_, cx| Looks::change(library, cx, |look| look.layout = Layout::Folders));
    go(&workspace, Route::library(library), cx);
    click("PushButton scan-library", cx);
    wait(cx, "all are there", move |_, cx| titles(library, cx).len() == 3);

    let scan_comedy = |cx: &mut VisualTestContext| {
        let at = cx.debug_bounds("folder-0").unwrap().center();
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        cx.simulate_keystrokes("down down enter");
    };
    let log_has =
        |text: &'static str| move |_: &mut Window, cx: &mut App| cx.global::<Logbook>().plain(false).contains(text);
    scan_comedy(cx);
    wait(cx, "it says that nothing is new", log_has("Nothing has changed"));
    wait(cx, "the log names the folder", log_has("Scanning “Comedy” in Films (Done"));

    add("Comedy/Low Tide (1961).mkv");
    add("Night Ferry (1970)/Night Ferry.mkv");
    scan_comedy(cx);
    wait(cx, "the new one in the folder is there", move |_, cx| titles(library, cx).len() == 4);

    // The folder of a title.
    add("Salt Road (1998)/Salt Road (1998) - 4K.mkv");
    let size = move |cx: &App| titles(library, cx).iter().find(|title| title.name() == "Salt Road").unwrap().size();
    let before = cx.update(|_, cx| size(cx));
    let item = ItemRef::Movie(movie_named(library, "Salt Road", cx));
    cx.update(|window, cx| run(Command::ScanTitles(library, vec![item]), window, cx));
    wait(cx, "it has two versions", move |_, cx| size(cx) > before);
    assert_eq!(cx.update(|_, cx| titles(library, cx).len()), 4, "what lies elsewhere waits for its own scan");
}
