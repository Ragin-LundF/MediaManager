//! Writing tags into MP3 files: allowed first, then shown, asked for, done and taken back.

use std::fs;
use std::path::Path;
use std::time::Duration;

use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
use mm_domain::ids::{AlbumId, ItemRef};
use mm_domain::jobs::JobKind;

use super::confirm::settle;
use super::extras::change_settings;
use super::harness::{start, wait};
use super::movie::{click, go, route, titles, wait_for};
use super::music::track;
use super::providers::start_with_source;
use super::settings;
use crate::app::actions::Back;
use crate::app::backend::{Backend, has_ended};
use crate::app::demo::link::Link;
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::ui::settings::Group;

const YES: &str = "PushButton confirm-write";
const WRITE: &str = "PushButton write-tags";

fn is_there(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    cx.debug_bounds(selector).is_some()
}

fn allow(on: bool, cx: &mut VisualTestContext) {
    change_settings(|settings| settings.write_mp3_tags = on, cx);
    cx.run_until_parked();
}

/// A job of this kind, and all others.
fn ended(kind: JobKind, cx: &mut VisualTestContext) {
    wait(cx, "the job ends", move |_, cx| {
        let jobs = LibraryData::global(cx).jobs();
        jobs.iter().any(|job| job.progress.kind == kind) && jobs.iter().all(has_ended)
    });
}

fn holds(file: &Path, text: &str) -> bool {
    fs::read(file).unwrap().windows(text.len()).any(|part| part == text.as_bytes())
}

#[gpui_kit::test]
fn tags_are_shown_asked_for_written_and_restored(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let temp = temp.path().canonicalize().unwrap();
    let music = temp.join("Sound");
    let files = [("1", "Dawn"), ("2", "Dusk"), ("3", "Rain")].map(|(disc, title)| {
        let folder = music.join(format!("Foxes/Night/Disc {disc}"));
        let album = format!("Night (Disc {disc})");
        track(&folder, "1.mp3", &[("ARTIST", "Foxes"), ("ALBUM", &album), ("TITLE", title), ("TRACKNUMBER", "1")]);
        folder.join("1.mp3")
    });
    let before = files.clone().map(|file| fs::read(file).unwrap());
    let same = |place: usize| fs::read(&files[place]).unwrap() == before[place];

    let (workspace, _, main) = start_with_source(&temp, cx);
    let (_, cx) = settings::open(main);
    settings::click("PushButton add-library", cx);
    settings::choose(&music, cx);
    settings::wait_for("new library", cx);
    cx.simulate_keystrokes("enter");
    wait(cx, "the music is there", |_, cx| {
        LibraryData::global(cx).libraries().first().is_some_and(|library| titles(library.id, cx).len() == 1)
    });
    main.update(|window, _| window.activate_window());
    let album = main.update(|_, cx| titles(LibraryData::global(cx).libraries()[0].id, cx)[0].item());
    let ItemRef::Album(album) = album else { panic!() };
    ended(JobKind::Scan, main);

    // Off: no way in, and the page says why if it is opened all the same.
    go(&workspace, Route::Album(album), main);
    wait_for("track-2", main);
    assert!(!is_there(WRITE, main));
    go(&workspace, Route::WriteTags(album, None), main);
    wait_for("PushButton leave", main);
    assert!(!is_there("tag-file-0", main) && !is_there(WRITE, main));
    main.dispatch_action(Back);

    allow(true, main);
    click(WRITE, main);
    assert_eq!(route(&workspace, main), Route::WriteTags(album, None));
    wait_for("tag-file-2", main);
    // The second file stays out, by key.
    main.simulate_keystrokes("down down space");
    // Without an answer nothing happens.
    click(WRITE, main);
    wait_for(YES, main);
    main.simulate_keystrokes("escape");
    settle(main);
    assert!((0..3).all(same));
    click(WRITE, main);
    wait_for(YES, main);
    settle(main);
    main.update(|window, _| window.refresh());
    click(YES, main);
    ended(JobKind::WriteTags, main);
    wait_for("tag-run-0", main);
    assert_eq!(route(&workspace, main), Route::Album(album), "back at the album");
    assert!(!same(0) && same(1) && !same(2));
    assert!(!holds(&files[0], "(Disc") && holds(&files[1], "(Disc 2)"));

    // Restoring works without the permission, and asks as well.
    allow(false, main);
    click("PushButton restore-tags-0", main);
    wait_for(YES, main);
    assert!(!same(0));
    settle(main);
    main.update(|window, _| window.refresh());
    click(YES, main);
    ended(JobKind::RestoreTags, main);
    assert!((0..3).all(same));
    // The page asks for the runs again.
    for _ in 0..500 {
        if !is_there("PushButton restore-tags-0", main) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(is_there("tag-run-0", main) && !is_there("PushButton restore-tags-0", main));

    // The history has it, too, until the user removes what was saved.
    go(&workspace, Route::RenameHistory, main);
    wait_for("tag-run-0", main);
    let app = main.update(|_, cx| Backend::app(cx)).unwrap();
    let (view, cx) = settings::open(main);
    settings::show(&view, Group::System, cx);
    // The button does nothing until the size is known.
    for _ in 0..500 {
        settings::click("PushButton remove-tag-backups", cx);
        if cx.debug_bounds("dialog-0").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    settings::wait_for("dialog-0", cx);
    settle(cx);
    assert!(cx.foreground_executor.block_test(app.tag_backup_size()).unwrap() > 0, "it asks first");
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let question = cx.debug_bounds("dialog-0").unwrap();
    let remove = question.bottom_right() - gpui_kit::point(gpui_kit::px(50.), gpui_kit::px(32.));
    cx.simulate_click(remove, Modifiers::none());
    wait(cx, "all is removed", |_, _| fs::read_dir(temp.join("data/tag-backups")).unwrap().next().is_none());
}

#[gpui_kit::test]
fn one_track_can_be_chosen_in_its_menu(cx: &mut TestAppContext) {
    let (workspace, cx) = start("album/music-1?state=tags", cx);
    let Route::Album(album) = Link::parse("album/music-1").route else { panic!() };
    assert!(is_there("tags-unfinished", cx), "a song without its name is told");
    let track = cx.debug_bounds("track-2").unwrap().center();
    cx.simulate_mouse_down(track, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(track, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    // The demo writes nothing, so its menu does not lead there either.
    cx.simulate_keystrokes("down down down enter");
    assert_eq!(route(&workspace, cx), Route::Album(album));
}

#[gpui_kit::test]
fn the_preview_has_all_states(cx: &mut TestAppContext) {
    let (workspace, cx) = start("tags/music-1", cx);
    let page = Link::parse("tags/music-1").route;
    assert!(is_there("tag-file-0", cx));
    // Those that stay are at the end, with the reason.
    for _ in 0..40 {
        cx.simulate_keystrokes("down");
    }
    assert!(is_there("tag-refused-0", cx));
    // The demo shows the page and writes nothing.
    click(WRITE, cx);
    assert!(!is_there(YES, cx));
    for state in ["looking", "error", "none"] {
        go(&workspace, Route::RenameHistory, cx);
        cx.update(|_, cx| crate::app::demo::install(false, true, Some(state), cx));
        go(&workspace, page.clone(), cx);
        assert!(is_there("PushButton leave", cx) && !is_there(WRITE, cx), "{state}");
    }
    // Gone, or not an album.
    go(&workspace, Route::WriteTags(AlbumId(1), None), cx);
    assert!(is_there("PushButton leave", cx));
}
