//! Preview, run and undo of renames.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::{Fixture, fixture, wait};
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_domain::movies::MovieLayout;
use mm_domain::rename::{ConflictReason, RenameRunState};

fn scanned(kind: LibraryKind, files: &[(&str, &str)]) -> (Fixture, LibraryId) {
    let fixture = fixture();
    let mut settings = wait(fixture.app.settings()).unwrap();
    "${title} (${year})".clone_into(&mut settings.default_profile.templates.movie_file);
    wait(fixture.app.save_settings(settings)).unwrap();
    for (path, content) in files {
        fixture.write(&format!("Media/{path}"), content);
    }
    let library = fixture.add_library("Media", kind);
    fixture.scan(library);
    (fixture, library)
}

fn all_movies(fixture: &Fixture, library: LibraryId) -> Vec<ItemRef> {
    fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect()
}

#[test]
fn an_item_with_a_taken_name_is_skipped_and_undo_restores_the_rest() {
    let (fixture, library) = scanned(
        LibraryKind::Movies,
        &[
            ("heat.1995.dvdrip/heat.1995.mkv", "video"),
            ("heat.1995.dvdrip/heat.1995.de.srt", "text"),
            ("up.2009.mkv", "other"),
            ("ran.1985/ran.mkv", "third"),
            ("Good (2001)/Good (2001).mkv", "right already"),
        ],
    );
    let original = fixture.files("Media");
    fixture.write("Media/Ran (1985)/Ran (1985).mkv", "in the way, and new to the library");
    let taken = fixture.files("Media");
    let items = all_movies(&fixture, library);
    let mut plan = wait(fixture.app.preview_rename(library, items.clone())).unwrap();
    assert_eq!(plan.items.len(), 3, "the right name is left out");
    // The library learns of it only now, so the preview above could not know.
    fixture.scan(library);
    let fresh = wait(fixture.app.preview_rename(library, items)).unwrap();
    let conflicts: Vec<_> = fresh.items.iter().flat_map(|item| &item.conflicts).map(|found| found.reason).collect();
    assert_eq!(conflicts, [ConflictReason::TargetExists]);
    plan.items.retain(|item| !fresh.items.iter().any(|other| other.item == item.item && !other.conflicts.is_empty()));
    plan.items.extend(fresh.items.into_iter().filter(|item| !item.conflicts.is_empty()));

    let errors = fixture.finish(fixture.app.start_rename(library, plan));

    assert_eq!(errors, [("ran".to_owned(), ErrorCode::TargetExists)]);
    assert_eq!(
        fixture.files("Media"),
        [
            "Good (2001)/Good (2001).mkv",
            "Ran (1985)/Ran (1985).mkv",
            "heat (1995)/heat (1995).de.srt",
            "heat (1995)/heat (1995).mkv",
            "ran.1985/ran.mkv",
            "up (2009)/up (2009).mkv"
        ]
    );
    let up = fixture.movie(library, "up");
    assert_eq!((up.folder.to_str().unwrap(), up.layout), ("up (2009)", MovieLayout::OwnFolder));
    let before = fixture.movie(library, "heat");
    fixture.scan(library);
    assert_eq!(fixture.movie(library, "heat"), before, "the scan knows the new paths");

    let runs = wait(fixture.app.rename_runs()).unwrap();
    assert_eq!((runs[0].state, runs[0].item_count), (RenameRunState::Finished, 2));
    assert_eq!(fixture.finish(fixture.app.undo_rename(runs[0].id)), []);
    assert_eq!(fixture.files("Media"), taken);
    assert_ne!(taken, original);
    assert_eq!(wait(fixture.app.rename_runs()).unwrap()[0].state, RenameRunState::Undone);
    assert_eq!(fixture.movie(library, "up").layout, MovieLayout::SharedFolder);
    assert_eq!(wait(fixture.app.interrupted_renames()).unwrap(), []);
}

#[test]
fn a_file_that_changed_since_the_preview_stays() {
    let (fixture, library) =
        scanned(LibraryKind::Movies, &[("heat.1995/heat.mkv", "video"), ("up.2009/up.mkv", "other")]);
    let plan = wait(fixture.app.preview_rename(library, all_movies(&fixture, library))).unwrap();
    fixture.write("Media/heat.1995/heat.mkv", "still copying");
    let errors = fixture.finish(fixture.app.start_rename(library, plan));
    assert_eq!(errors, [("heat".to_owned(), ErrorCode::InvalidData)]);
    assert_eq!(fixture.files("Media"), ["heat.1995/heat.mkv", "up (2009)/up (2009).mkv"]);
}

#[test]
fn an_interrupted_rename_is_found_and_undone() {
    let (fixture, library) = scanned(LibraryKind::Movies, &[("heat.1995/heat.mkv", "video")]);
    let plan = wait(fixture.app.preview_rename(library, all_movies(&fixture, library))).unwrap();
    // As if the app had died right after moving the folder.
    fixture.store().begin_rename(&plan, mm_domain::ids::Timestamp(1)).unwrap();
    std::fs::rename(fixture.path("Media/heat.1995"), fixture.path("Media/heat (1995)")).unwrap();
    let fixture = fixture.reopen();

    let runs = wait(fixture.app.interrupted_renames()).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(fixture.finish(fixture.app.undo_rename(runs[0].id)), []);
    assert_eq!(fixture.files("Media"), ["heat.1995/heat.mkv"]);
    assert_eq!(wait(fixture.app.interrupted_renames()).unwrap(), []);
}

#[test]
fn lists_know_which_names_differ() {
    let (fixture, library) =
        scanned(LibraryKind::Movies, &[("heat.1995/heat.mkv", "video"), ("Up (2009)/Up (2009).mkv", "other")]);
    let wrong = || {
        let movies = fixture.movies(library).into_iter();
        movies.filter(|movie| movie.name_differs).map(|movie| movie.title).collect::<Vec<_>>()
    };
    let becomes = |expected: &[&str]| {
        for _ in 0..500 {
            if wrong() == expected {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        false
    };
    assert!(becomes(&["heat"]));
    let plan = wait(fixture.app.preview_rename(library, all_movies(&fixture, library))).unwrap();
    fixture.finish(fixture.app.start_rename(library, plan));
    assert!(becomes(&[]));
}

#[test]
fn a_show_moves_with_its_episodes() {
    let (fixture, library) = scanned(
        LibraryKind::Tv,
        &[
            ("dark.2017/s1/dark.s01e01.mkv", "a"),
            ("dark.2017/s1/dark.s01e01.nfo", "<x/>"),
            ("dark.2017/poster.jpg", "p"),
        ],
    );
    let show = wait(fixture.app.shows(Some(library))).unwrap()[0].clone();
    assert_eq!(show.folder_name, "dark.2017");
    let before = fixture.files("Media");
    let plan = wait(fixture.app.preview_rename(library, vec![ItemRef::Show(show.id)])).unwrap();
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    let after = fixture.files("Media");
    assert!(after.iter().all(|path| path.starts_with("dark (2017)/")), "{after:?}");
    let detail = wait(fixture.app.show(show.id)).unwrap().unwrap();
    assert_eq!(detail.show.folder.to_str(), Some("dark (2017)"));
    let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
    assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);
    assert_eq!(fixture.files("Media"), before);
    assert_eq!(wait(fixture.app.show(show.id)).unwrap().unwrap(), wait_same(&detail));
}

fn wait_same(detail: &mm_app::ShowDetail) -> mm_app::ShowDetail {
    let mut detail = detail.clone();
    detail.show.folder = "dark.2017".into();
    for file in &mut detail.show.files {
        file.path = "dark.2017/poster.jpg".into();
    }
    detail
}
