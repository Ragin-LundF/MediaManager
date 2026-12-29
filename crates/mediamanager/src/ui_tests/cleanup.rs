//! The page "Clean Up": it picks nothing itself, and only what was picked and is still the same goes.

use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime};

use gpui_kit::TestAppContext;
use mm_domain::jobs::ErrorCode;

use super::confirm::{is_there, settle};
use super::harness::{start, wait};
use super::movie::{add_library, click, go, route, wait_for};
use super::providers::start_with_source;
use crate::app::backend::{Backend, has_ended};
use crate::app::i18n::t;
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::settings_model::SettingsModel;
use crate::ui::jobs::job_text;

const LOOK: &str = "PushButton look";
const TRASH: &str = "PushButton clean-up";
const YES: &str = "PushButton confirm-write";

/// Nothing that changed today is listed.
fn make_old(path: &Path) {
    if path.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            make_old(&entry.unwrap().path());
        }
    }
    let days = Duration::from_hours(24 * 3);
    File::open(path).unwrap().set_modified(SystemTime::now() - days).unwrap();
}

fn leave(films: &Path, folder: &str) {
    fs::create_dir_all(films.join(folder)).unwrap();
    fs::write(films.join(folder).join("Movie.nfo"), "<movie/>").unwrap();
}

#[gpui_kit::test]
fn only_what_was_picked_and_is_the_same_goes(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().canonicalize().unwrap();
    let films = folder.join("Films");
    fs::create_dir_all(films.join("Empty (1970)")).unwrap();
    for name in ["Gone (1971)", "Grown (1972)", "Kept (1973)"] {
        leave(&films, name);
    }
    make_old(&films);
    let (workspace, _, cx) = start_with_source(&folder, cx);
    add_library(&folder, &["Salt Road (1998)"], cx);

    go(&workspace, Route::CleanUp, cx);
    assert!(!is_there("leftover-0", cx), "it looks only when asked");
    click(LOOK, cx);
    // Two sections, the empty folder and three without a video. The film is new and has one.
    wait_for("leftover-5", cx);
    assert!(!is_there("leftover-6", cx) && is_there("picked-0", cx), "nothing is picked");
    click(TRASH, cx);
    settle(cx);
    assert!(!is_there(YES, cx), "there is nothing to ask");

    // "Gone" with the mouse, "Grown" with the keyboard.
    click("leftover-3", cx);
    cx.simulate_keystrokes("down space");
    assert!(is_there("picked-2", cx));
    click(TRASH, cx);
    wait_for(YES, cx);
    assert!(!is_there("confirm-may-delete", cx));
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(is_there("picked-2", cx) && films.join("Gone (1971)").exists());

    cx.update(|_, cx| cx.global_mut::<SettingsModel>().0.delete_without_trash = true);
    click(TRASH, cx);
    wait_for(YES, cx);
    assert!(is_there("confirm-may-delete", cx), "there may be no trash");
    // Somebody copies a film while the question is open.
    fs::write(films.join("Grown (1972)/Grown (1972).mkv"), "film").unwrap();
    click(YES, cx);
    let ended = |cx: &gpui_kit::App| {
        let job = LibraryData::global(cx).jobs().iter().find(|job| job_text(job, cx) == t("job.cleanup"));
        job.filter(|job| has_ended(job)).map(|job| job.progress.id)
    };
    wait(cx, "it is done", |_, cx| ended(cx).is_some());
    let errors = cx.update(|_, cx| Backend::app(cx).unwrap().job_errors(ended(cx).unwrap()));
    let errors: Vec<_> = errors.iter().map(|error| (error.label.as_str(), error.code)).collect();
    assert_eq!(errors, [("Grown (1972)", ErrorCode::Changed)]);
    for _ in 0..500 {
        settle(cx);
        if !is_there("leftover-5", cx) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(is_there("leftover-4", cx) && !is_there("leftover-5", cx) && is_there("picked-0", cx));
    let mut left: Vec<_> = fs::read_dir(&films).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, ["Empty (1970)", "Grown (1972)", "Kept (1973)", "Salt Road (1998)"]);
}

#[gpui_kit::test]
fn the_demo_shows_all_states_and_changes_nothing(cx: &mut TestAppContext) {
    let (workspace, cx) = start("cleanup?width=1000&height=700&state=away", cx);
    assert!(is_there("empty", cx));
    click(LOOK, cx);
    assert!(is_there("leftovers-away", cx) && is_there("picked-0", cx));
    // The first section as a whole, then without one.
    cx.simulate_keystrokes("down space");
    assert!(is_there("picked-3", cx));
    cx.simulate_keystrokes("down down space");
    assert!(is_there("picked-2", cx));
    click(TRASH, cx);
    settle(cx);
    assert!(!is_there(YES, cx));
    cx.simulate_keystrokes("escape");
    assert_ne!(route(&workspace, cx), Route::CleanUp);
}

#[gpui_kit::test]
fn what_is_in_a_folder_shows_before_it_is_picked(cx: &mut TestAppContext) {
    let (_, cx) = start("cleanup?width=1000&height=700&state=incomplete", cx);
    click(LOOK, cx);
    assert!(is_there("leftovers-incomplete", cx) && !is_there("leftovers-away", cx));
    // Three empty folders and their section, the next section, and the folder with five files.
    click("PushButton open-leftover-5", cx);
    assert!(is_there("leftover-10", cx) && is_there("picked-0", cx), "it is only shown");
    assert!(!is_there("PushButton open-leftover-6", cx) && is_there("PushButton open-leftover-11", cx));
    // A file is not picked by itself.
    cx.simulate_keystrokes("down space");
    assert!(is_there("picked-0", cx));
    // Back to the folder, which closes.
    cx.simulate_keystrokes("left space");
    assert!(is_there("picked-1", cx) && is_there("PushButton open-leftover-6", cx));
    cx.simulate_keystrokes("right");
    assert!(!is_there("PushButton open-leftover-6", cx) && is_there("picked-1", cx));
}
