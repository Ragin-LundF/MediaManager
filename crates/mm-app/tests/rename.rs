//! Preview, run and undo of renames.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::path::{Path, PathBuf};

use common::{Fixture, fixture, wait};
use mm_app::{Files, ImageChoice};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::FileRole;
use mm_domain::ids::{ItemRef, LibraryId, RenameRunId, Timestamp};
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_domain::movies::MovieLayout;
use mm_domain::rename::{ConflictReason, RenameOperation, RenameRunState, missing_files};
use mm_domain::tv::EpisodeNumber;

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

fn edit_plot(fixture: &Fixture, library: LibraryId, title: &str) {
    let before = fixture.movie(library, title);
    let mut after = before.clone();
    after.metadata.plot = Some("Mine".to_owned());
    assert_eq!(wait(fixture.app.save_movie(before, after, Files::Write)).unwrap().problems, []);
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
    assert_eq!(errors, [("heat".to_owned(), ErrorCode::Changed)]);
    assert_eq!(fixture.files("Media"), ["heat.1995/heat.mkv", "up (2009)/up (2009).mkv"]);
}

#[test]
fn an_item_that_is_different_since_the_preview_stays() {
    let files = [("up.2009.mkv", "video"), ("heat.1995.mkv", "other"), ("ran.1985.mkv", "third")];
    let (fixture, library) = scanned(LibraryKind::Movies, &files);
    let plan = wait(fixture.app.preview_rename(library, all_movies(&fixture, library))).unwrap();
    edit_plot(&fixture, library, "up");
    fixture.write("Media/heat.1995.mkv", "another film");
    fixture.scan(library);

    let mut errors = fixture.finish(fixture.app.start_rename(library, plan));

    errors.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(errors, [("heat".to_owned(), ErrorCode::Changed), ("up".to_owned(), ErrorCode::Changed)]);
    assert_eq!(fixture.files("Media"), ["heat.1995.mkv", "ran (1985)/ran (1985).mkv", "up.2009.mkv", "up.2009.nfo"]);
    let plan = wait(fixture.app.preview_rename(library, all_movies(&fixture, library))).unwrap();
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    assert_eq!(fixture.files("Media/up (2009)"), ["up (2009).mkv", "up (2009).nfo"]);
}

#[test]
fn what_is_written_beside_a_rename_stays_with_its_video() {
    let files: Vec<_> = (0..200).map(|number| format!("film{number:03}.2001.mkv")).collect();
    let files: Vec<_> = files.iter().map(|path| (path.as_str(), "video")).collect();
    let (fixture, library) = scanned(LibraryKind::Movies, &files);
    let items = all_movies(&fixture, library);
    let plan = wait(fixture.app.preview_rename(library, items.clone())).unwrap();
    let rename = fixture.app.start_rename(library, plan);
    let write = fixture.app.start_nfo_write(library, items, false, Files::Write);
    for number in (0..200).step_by(20) {
        edit_plot(&fixture, library, &format!("film{number:03}"));
    }

    let errors = fixture.finish(rename);

    assert!(errors.iter().all(|(_, code)| *code == ErrorCode::Changed), "{errors:?}");
    assert_eq!(fixture.app.job_errors(write), []);
    let files = fixture.files("Media");
    assert_eq!(files.len(), 400);
    for pair in files.chunks(2) {
        assert_eq!(pair[0].strip_suffix(".mkv"), pair[1].strip_suffix(".nfo"), "{pair:?}");
    }
}

#[test]
fn the_parts_of_a_movie_have_their_folder_again_after_an_undo() {
    let (fixture, library) = scanned(
        LibraryKind::Movies,
        &[
            ("A-H/Heat (1995) CD1/Heat CD1.avi", "one"),
            ("A-H/Heat (1995) CD2/Heat CD2.avi", "two"),
            ("A-H/Alien (1979)/Alien (1979).mkv", "other"),
            ("I-Z/Ran (1985)/CD1/ran.avi", "three"),
            ("I-Z/Ran (1985)/CD2/ran.avi", "four"),
        ],
    );
    let before = fixture.files("Media");
    let folders = || ["Heat", "Ran"].map(|title| fixture.movie(library, title).folder);
    let old_folders = folders();
    let plan = wait(fixture.app.preview_rename(library, all_movies(&fixture, library))).unwrap();
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
    assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);
    assert_eq!((fixture.files("Media"), folders()), (before, old_folders));

    let heat = vec![ItemRef::Movie(fixture.movie(library, "Heat").id)];
    assert_eq!(fixture.finish(fixture.app.start_trash(library, heat, Files::Write)), []);
    assert_eq!(fixture.world.trash(), ["Heat (1995) CD1", "Heat (1995) CD2"]);
    assert_eq!(fixture.titles(library), ["Alien", "Ran"]);
}

#[test]
fn what_was_written_after_a_rename_comes_back_with_its_video() {
    let (fixture, library) =
        scanned(LibraryKind::Movies, &[("up.2009.mkv", "video"), ("heat.1995/heat.mkv", "other"), ("ran.mkv", "x")]);
    let plan = wait(fixture.app.preview_rename(library, all_movies(&fixture, library))).unwrap();
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    edit_plot(&fixture, library, "up");
    edit_plot(&fixture, library, "heat");
    let up = ItemRef::Movie(fixture.movie(library, "up").id);
    let image = ImageChoice::Url("https://images.test/up.jpg".to_owned());
    wait(fixture.app.set_artwork(up, ArtworkKind::Poster, image, Files::Write)).unwrap();
    assert!(fixture.files("Media/up (2009)").contains(&"poster.jpg".to_owned()));

    let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
    let errors = fixture.finish(fixture.app.undo_rename(run));

    // Among other movies nobody could tell whose `poster.jpg` it is.
    assert_eq!(errors, [("up".to_owned(), ErrorCode::OthersLeft)]);
    assert_eq!(
        fixture.files("Media"),
        [
            "heat.1995/heat.mkv",
            "heat.1995/heat.nfo",
            "ran.mkv",
            "up (2009)/poster.jpg",
            "up.2009-poster.jpg",
            "up.2009.mkv",
            "up.2009.nfo"
        ]
    );
    let nfo = fixture.movie(library, "up").files.into_iter().find(|file| file.role == FileRole::Nfo).unwrap();
    assert_eq!(nfo.path.to_str(), Some("up.2009.nfo"));
}

#[test]
fn an_interrupted_rename_is_found_and_undone() {
    let (fixture, library) = scanned(LibraryKind::Movies, &[("heat.1995/heat.mkv", "video")]);
    let plan = wait(fixture.app.preview_rename(library, all_movies(&fixture, library))).unwrap();
    // As if the app had died right after moving the folder.
    fixture.store().begin_rename(&plan, Timestamp(1)).unwrap();
    std::fs::rename(fixture.path("Media/heat.1995"), fixture.path("Media/heat (1995)")).unwrap();
    let fixture = fixture.reopen();

    let runs = wait(fixture.app.interrupted_renames()).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(fixture.finish(fixture.app.undo_rename(runs[0].id)), []);
    assert_eq!(fixture.files("Media"), ["heat.1995/heat.mkv"]);
    assert_eq!(wait(fixture.app.interrupted_renames()).unwrap(), []);
}

#[test]
fn an_undo_after_a_scan_found_the_new_names_gives_the_library_the_old_ones() {
    let (fixture, library) = scanned(LibraryKind::Movies, &[("heat.1995/heat.mkv", "video")]);
    let before = fixture.movie(library, "heat");
    let plan = wait(fixture.app.preview_rename(library, all_movies(&fixture, library))).unwrap();
    let run = fixture.store().begin_rename(&plan, Timestamp(1)).unwrap();
    std::fs::rename(fixture.path("Media/heat.1995"), fixture.path("Media/heat (1995)")).unwrap();
    let fixture = fixture.reopen();
    fixture.scan(library);
    assert_eq!(fixture.movie(library, "heat").folder.to_str(), Some("heat (1995)"));

    assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);

    assert_eq!(fixture.files("Media"), ["heat.1995/heat.mkv"]);
    let after = fixture.movie(library, "heat");
    assert_eq!((after.id, &after.folder, &after.files[0].path), (before.id, &before.folder, &before.files[0].path));
}

#[test]
fn an_interrupted_rename_that_is_kept_is_not_asked_about_again() {
    let (fixture, library) = scanned(LibraryKind::Movies, &[("heat.1995/heat.mkv", "video")]);
    let plan = wait(fixture.app.preview_rename(library, all_movies(&fixture, library))).unwrap();
    let run = fixture.store().begin_rename(&plan, Timestamp(1)).unwrap();
    std::fs::rename(fixture.path("Media/heat.1995"), fixture.path("Media/heat (1995)")).unwrap();
    let fixture = fixture.reopen();
    wait(fixture.app.keep_rename(run)).unwrap();
    assert_eq!(wait(fixture.app.interrupted_renames()).unwrap(), []);
    let fixture = fixture.reopen();
    assert_eq!(wait(fixture.app.interrupted_renames()).unwrap(), []);
    let known = wait(fixture.app.rename_runs()).unwrap().remove(0);
    assert_eq!((known.state, known.library_id, known.title_count), (RenameRunState::Kept, library, 1));

    // The journal never heard of the folder that moved.
    assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);
    assert_eq!(fixture.files("Media"), ["heat.1995/heat.mkv"]);
}

/// Two movies that have each other's names, and the run that swaps them.
fn swapped(video: &str) -> (Fixture, LibraryId, RenameRunId) {
    let nfo = |title, year| format!("<movie><title>{title}</title><year>{year}</year></movie>");
    let (up, ran) = (nfo("Up", 2009), nfo("Ran", 1985));
    let (first, second) = (format!("Ran (1985)/{video}"), format!("Up (2009)/{video}"));
    let files = [("Ran (1985)/movie.nfo", &*up), ("Up (2009)/movie.nfo", &*ran), (&*first, "a"), (&*second, "bb")];
    let (fixture, library) = scanned(LibraryKind::Movies, &files);
    let plan = wait(fixture.app.preview_rename(library, all_movies(&fixture, library))).unwrap();
    assert!(plan.items.iter().any(|item| item.operations.iter().any(RenameOperation::is_detour)), "{plan:?}");
    let run = fixture.store().begin_rename(&plan, Timestamp(1)).unwrap();
    (fixture, library, run)
}

#[test]
fn an_undo_never_calls_swapped_names_undone_when_it_cannot_know() {
    for video in ["Movie.mkv", "VIDEO_TS/VTS_01_1.VOB"] {
        for is_scanned in [false, true] {
            let (fixture, library, run) = swapped(video);
            for operation in fixture.store().rename_operations(run).unwrap() {
                let path = |path: &PathBuf| fixture.path("Media").join(path);
                match &operation.operation {
                    RenameOperation::CreateFolder { path: folder } => std::fs::create_dir(path(folder)).unwrap(),
                    RenameOperation::Move { from, to } => std::fs::rename(path(from), path(to)).unwrap(),
                    RenameOperation::RemoveEmptyFolder { path: folder } => _ = std::fs::remove_dir(path(folder)),
                    RenameOperation::Trash { .. } => unreachable!("nothing is unwanted"),
                }
            }
            // The power went out and took all marks along.
            let fixture = fixture.reopen();
            if is_scanned {
                fixture.scan(library);
            }
            let errors = fixture.finish(fixture.app.undo_rename(run));
            assert!(errors.iter().any(|(_, code)| *code == ErrorCode::Unclear), "{video}, {is_scanned}: {errors:?}");
            assert_eq!(
                wait(fixture.app.rename_runs()).unwrap()[0].state,
                RenameRunState::Open,
                "{video}, {is_scanned}"
            );
        }
    }
}

#[test]
fn an_undo_knows_that_names_were_not_swapped_yet() {
    let (fixture, library, run) = swapped("Movie.mkv");
    let files = fixture.files("Media");
    let fixture = fixture.reopen();
    fixture.scan(library);
    assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);
    assert_eq!(fixture.files("Media"), files);
    assert_eq!(wait(fixture.app.rename_runs()).unwrap()[0].state, RenameRunState::Undone);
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

#[test]
fn more_backdrops_and_actors_move_with_their_title() {
    let extras = ["extrafanart/fanart1.jpg", "backdrop1.jpg", ".actors/Ada_Marlow.jpg"];
    for (kind, video, from, to) in [
        (LibraryKind::Movies, "heat.1995.mkv", "heat.1995.dvdrip", "Heat (1995)"),
        (LibraryKind::Tv, "s1/dark.s01e01.mkv", "dark.2017", "dark (2017)"),
    ] {
        let (video, extras) = (format!("{from}/{video}"), extras.map(|name| (name, format!("{from}/{name}"))));
        let mut files = vec![(video.as_str(), "video")];
        files.extend(extras.iter().map(|(name, path)| (path.as_str(), *name)));
        let (fixture, library) = scanned(kind, &files);
        let before = fixture.files("Media");
        let items = match kind {
            LibraryKind::Movies => all_movies(&fixture, library),
            _ => vec![ItemRef::Show(wait(fixture.app.shows(None)).unwrap()[0].id)],
        };

        let plan = wait(fixture.app.preview_rename(library, items)).unwrap();
        assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);

        for (name, path) in &extras {
            assert_eq!(fixture.read(&format!("Media/{to}/{name}")), *name);
            assert!(!fixture.path(&format!("Media/{path}")).exists());
        }
        let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
        assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);
        assert_eq!(fixture.files("Media"), before);
    }
}

#[test]
fn an_unplugged_drive_whose_folder_is_still_there_settles_nothing() {
    for is_kept in [true, false] {
        let (fixture, _, run) = swapped("heat.mkv");
        let operations = fixture.store().rename_operations(run).unwrap();
        let hidden = operations.iter().position(|operation| operation.operation.is_detour()).unwrap();
        for operation in &operations[..=hidden] {
            if let RenameOperation::Move { from, to } = &operation.operation {
                std::fs::rename(fixture.path("Media").join(from), fixture.path("Media").join(to)).unwrap();
            }
        }
        let fixture = fixture.reopen();
        std::fs::rename(fixture.path("Media"), fixture.path("unplugged")).unwrap();
        // Finder leaves this one behind.
        fixture.write("Media/.DS_Store", "");
        let state = || wait(fixture.app.rename_runs()).unwrap()[0].state;

        if is_kept {
            assert!(wait(fixture.app.keep_rename(run)).is_err());
        } else {
            let errors = fixture.finish(fixture.app.undo_rename(run));
            assert!(!errors.is_empty() && errors.iter().all(|(_, code)| *code == ErrorCode::NotFound), "{errors:?}");
        }
        assert_eq!(state(), RenameRunState::Open);
        assert_eq!(fixture.files("Media"), [".DS_Store"]);

        std::fs::remove_dir_all(fixture.path("Media")).unwrap();
        std::fs::rename(fixture.path("unplugged"), fixture.path("Media")).unwrap();
        assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);
        assert_eq!(state(), RenameRunState::Undone);
        assert_eq!(fixture.files("Media").len(), 4);
    }
}

/// Does the operations of an interrupted swap up to the hidden file, and gives that file.
fn cut_off_at_detour(fixture: &Fixture, run: RenameRunId) -> PathBuf {
    for operation in fixture.store().rename_operations(run).unwrap() {
        let RenameOperation::Move { from, to } = &operation.operation else { continue };
        std::fs::rename(fixture.path("Media").join(from), fixture.path("Media").join(to)).unwrap();
        if operation.operation.is_detour() {
            return to.clone();
        }
    }
    unreachable!("a swap has a detour")
}

#[test]
fn a_hidden_file_the_user_deleted_does_not_keep_a_run_open() {
    for is_kept in [true, false] {
        let (fixture, _, run) = swapped("heat.mkv");
        let hidden = cut_off_at_detour(&fixture, run);
        let fixture = fixture.reopen();
        let path = fixture.path("Media").join(&hidden);
        if path.is_dir() {
            std::fs::remove_dir_all(path).unwrap();
        } else {
            std::fs::remove_file(path).unwrap();
        }
        let left = fixture.files("Media");

        let reported = if is_kept {
            wait(fixture.app.keep_rename(run)).unwrap()
        } else {
            let errors = fixture.finish(fixture.app.undo_rename(run));
            assert!(errors.iter().all(|(_, code)| *code == ErrorCode::Missing), "{errors:?}");
            errors.into_iter().map(|(label, _)| label).collect()
        };

        assert!(matches!(&reported[..], [names] if names.contains(hidden.to_str().unwrap())), "{reported:?}");
        let known = wait(fixture.app.rename_runs()).unwrap().remove(0);
        let state = if is_kept { RenameRunState::Kept } else { RenameRunState::Undone };
        assert_eq!((known.state, known.missing_count), (state, 1));
        assert_eq!(fixture.files("Media"), left, "nothing else is touched");
        let operations = wait(fixture.app.rename_operations(run)).unwrap();
        let names = missing_files(&operations);
        assert!(names.len() == 1 && names[0].len() == 3 && names[0][2] == hidden, "{names:?}");
        // The history still tells it, and after "Keep" an undo can close it too.
        if is_kept {
            assert_eq!(fixture.finish(fixture.app.undo_rename(run)).len(), 1);
            assert_eq!(wait(fixture.app.rename_runs()).unwrap()[0].state, RenameRunState::Undone);
        }
    }
}

#[test]
#[cfg(unix)]
fn a_folder_that_cannot_be_read_leaves_a_run_open() {
    use std::os::unix::fs::PermissionsExt as _;
    let (fixture, _, run) = swapped("heat.mkv");
    let operations = fixture.store().rename_operations(run).unwrap();
    let detour = operations.iter().position(|operation| operation.operation.is_detour()).unwrap();
    cut_off_at_detour(&fixture, run);
    let RenameOperation::Move { from, to } = &operations[detour].operation else { unreachable!() };
    let folder = [from, to].into_iter().map(|path| path.parent().unwrap()).find(|path| !path.as_os_str().is_empty());
    let folder = fixture.path("Media").join(folder.unwrap_or(Path::new("")));
    let fixture = fixture.reopen();
    let allow = |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
    allow(0o000);
    let kept = wait(fixture.app.keep_rename(run));
    let errors = fixture.finish(fixture.app.undo_rename(run));
    allow(0o755);
    assert!(kept.is_err() && !errors.is_empty(), "{kept:?} {errors:?}");
    assert_eq!(wait(fixture.app.rename_runs()).unwrap()[0].state, RenameRunState::Open);
    assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);
}

/// Two titles that take each other's names are one item of the journal.
#[test]
fn an_undo_of_swapped_names_keeps_new_subtitles_with_their_video() {
    let nfo = |title, year| format!("<movie><title>{title}</title><year>{year}</year></movie>");
    let (up, ran) = (nfo("Up", 2009), nfo("Ran", 1985));
    let (first, second) = ("Ran (1985)/Ran (1985)", "Up (2009)/Up (2009)");
    let paths = [first, second].map(|path| (format!("{path}.mkv"), format!("{path}.srt")));
    let (movies, library) = scanned(
        LibraryKind::Movies,
        &[
            ("Ran (1985)/movie.nfo", &up),
            ("Up (2009)/movie.nfo", &ran),
            (&paths[0].0, "a"),
            (&paths[1].0, "bb"),
            (&paths[0].1, "first"),
            (&paths[1].1, "second"),
        ],
    );
    assert_swap(&movies, library, all_movies(&movies, library), [first, second]);

    let (first, second) = ("Show/Season 01/Show - S01E01", "Show/Season 01/Show - S01E02");
    let paths = [first, second].map(|path| (format!("{path}.mkv"), format!("{path}.srt")));
    let (series, library) = scanned(
        LibraryKind::Tv,
        &[(&paths[0].0, "a"), (&paths[1].0, "bb"), (&paths[0].1, "first"), (&paths[1].1, "second")],
    );
    let show = wait(series.app.shows(Some(library))).unwrap()[0].id;
    let episodes: Vec<_> = wait(series.app.episodes(show)).unwrap().into_iter().map(|row| row.id).collect();
    let to = |episode| vec![EpisodeNumber { season: 1, episode }];
    wait(series.app.renumber_episodes(show, vec![(episodes[0], to(2)), (episodes[1], to(1))], Files::AppOnly)).unwrap();
    assert_swap(&series, library, vec![ItemRef::Show(show)], [first, second]);
}

#[track_caller]
fn assert_swap(fixture: &Fixture, library: LibraryId, items: Vec<ItemRef>, [first, second]: [&str; 2]) {
    let before = fixture.files("Media");
    let plan = wait(fixture.app.preview_rename(library, items)).unwrap();
    assert!(plan.items.iter().any(|item| !item.also.is_empty()), "{plan:#?}");
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    let read = |path: &str| fixture.read(&format!("Media/{path}.srt"));
    assert_eq!((read(first), read(second)), ("second".to_owned(), "first".to_owned()));
    fixture.write(&format!("Media/{second}.srt"), "first, but better");
    fixture.scan(library);
    let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
    assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);
    assert_eq!(fixture.files("Media"), before);
    assert_eq!((read(first), read(second)), ("first, but better".to_owned(), "second".to_owned()));
}
