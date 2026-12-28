//! Renames of a movie whose versions lie in several folders, their undo, and what happens when they are cut off.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use common::{Fixture, movies_in, wait};
use mm_domain::ids::{ItemRef, LibraryId, Timestamp};
use mm_domain::movies::Movie;
use mm_domain::rename::{DETOUR_PREFIX, RenameOperation, RenamePlan, RenameRunState};

const HEAT: &str = "<movie><title>Heat</title><year>1995</year></movie>";
const OTHER: &str = "<movie><title>Another</title></movie>";

/// The kept movie and its other version, each with a poster and an NFO file.
struct Layout {
    name: &'static str,
    files: &'static [(&'static str, &'static str)],
}

const OWN_VERSION: Layout = Layout {
    name: "folder of the other version",
    files: &[
        ("heat.1995.x264/heat.mkv", "a"),
        ("heat.1995.x264/movie.nfo", HEAT),
        ("heat.1995.x264/poster.jpg", "kept"),
        ("Heat (1995)/another.mkv", "bb"),
        ("Heat (1995)/movie.nfo", OTHER),
        ("Heat (1995)/poster.jpg", "merged"),
        ("Heat (1995)/Subs/English.srt", "text"),
    ],
};

const LAYOUTS: &[Layout] = &[
    Layout {
        name: "other version in the root, right folder",
        files: &[
            ("Heat (1995)/heat.mkv", "a"),
            ("Heat (1995)/movie.nfo", HEAT),
            ("Heat (1995)/poster.jpg", "kept"),
            ("Heat (1995)/extrafanart/fanart1.jpg", "more"),
            ("another.mkv", "bb"),
            ("another.nfo", OTHER),
        ],
    },
    Layout {
        name: "other version in the root",
        files: &[
            ("heat.x/heat.mkv", "a"),
            ("heat.x/movie.nfo", HEAT),
            ("heat.x/poster.jpg", "kept"),
            ("another.mkv", "bb"),
            ("another.nfo", OTHER),
        ],
    },
    Layout {
        name: "other version in the folder around",
        files: &[
            ("Mixed/Heat/heat.mkv", "a"),
            ("Mixed/Heat/movie.nfo", HEAT),
            ("Mixed/Heat/poster.jpg", "kept"),
            ("Mixed/another.mkv", "bb"),
            ("Mixed/another.nfo", OTHER),
            ("Mixed/another.de.srt", "text"),
            ("Mixed/ran.mkv", "ccc"),
        ],
    },
    Layout {
        name: "other version in a folder inside",
        files: &[
            ("heat.x/heat.mkv", "a"),
            ("heat.x/heat.nfo", HEAT),
            ("heat.x/heat-poster.jpg", "kept"),
            ("heat.x/Second/another.mkv", "bb"),
            ("heat.x/Second/movie.nfo", OTHER),
            ("heat.x/Second/poster.jpg", "merged"),
        ],
    },
    OWN_VERSION,
    Layout {
        name: "own folder in another case",
        files: &[
            ("heat (1995)/heat.mkv", "a"),
            ("heat (1995)/movie.nfo", HEAT),
            ("heat (1995)/poster.jpg", "kept"),
            ("Second/another.mkv", "bb"),
            ("Second/movie.nfo", OTHER),
            ("Second/poster.jpg", "merged"),
        ],
    },
    Layout {
        name: "folder of the other version in another case",
        files: &[
            ("heat.x/heat.mkv", "a"),
            ("heat.x/movie.nfo", HEAT),
            ("heat.x/poster.jpg", "kept"),
            ("heat (1995)/another.mkv", "bb"),
            ("heat (1995)/movie.nfo", OTHER),
            ("heat (1995)/poster.jpg", "merged"),
        ],
    },
];

fn merged(layout: &Layout) -> (Fixture, LibraryId) {
    let (fixture, library) = movies_in(layout.files);
    let other = fixture.movies(library).into_iter().find(|movie| movie.title.eq_ignore_ascii_case("another")).unwrap();
    let heat = fixture.movie(library, "Heat").id;
    assert_eq!(fixture.finish(fixture.app.start_merge(library, heat, vec![other.id])), [], "{}", layout.name);
    (fixture, library)
}

type Tree = BTreeMap<String, String>;

fn tree(fixture: &Fixture) -> Tree {
    let files = fixture.files("Movies").into_iter();
    files.map(|file| (file.clone(), fixture.read(&format!("Movies/{file}")))).collect()
}

fn heat(fixture: &Fixture, library: LibraryId) -> Movie {
    let mut movie = fixture.movie(library, "Heat");
    movie.files.sort_by(|a, b| a.path.cmp(&b.path));
    movie
}

fn preview(fixture: &Fixture, library: LibraryId) -> RenamePlan {
    let items = vec![ItemRef::Movie(fixture.movie(library, "Heat").id)];
    let plan = wait(fixture.app.preview_rename(library, items)).unwrap();
    assert!(plan.items.iter().all(|item| item.conflicts.is_empty()), "{plan:?}");
    plan
}

fn paths(movie: &Movie) -> Vec<PathBuf> {
    movie.files.iter().map(|file| file.path.clone()).collect()
}

#[test]
fn a_rename_is_complete_and_its_undo_restores_all() {
    for layout in LAYOUTS {
        let name = layout.name;
        let (fixture, library) = merged(layout);
        let (files, movie) = (tree(&fixture), heat(&fixture, library));
        let plan = preview(&fixture, library);
        let errors = fixture.finish(fixture.app.start_rename(library, plan.clone()));
        assert_eq!(errors, [], "{name}: {plan:?}");

        let renamed = tree(&fixture);
        let (mut before, mut after): (Vec<_>, Vec<_>) = (files.values().collect(), renamed.values().collect());
        before.sort();
        after.sort();
        assert_eq!(before, after, "{name}: nothing is lost");
        assert!(!renamed.keys().any(|path| path.contains("Heat (1995)/Heat (1995)/")), "{name}: {renamed:?}");
        let found = heat(&fixture, library);
        assert!(found.folder.ends_with("Heat (1995)"), "{name}: {:?}", found.folder);
        for content in ["kept", HEAT] {
            let (path, _) = renamed.iter().find(|(_, other)| *other == content).unwrap();
            assert_eq!(PathBuf::from(path).parent(), Some(&*found.folder), "{name}: {renamed:?}");
        }
        for path in paths(&found) {
            assert!(renamed.contains_key(path.to_str().unwrap()), "{name}: {path:?} is not in {renamed:?}");
        }
        fixture.scan(library);
        assert_eq!(paths(&heat(&fixture, library)), paths(&found), "{name}");
        assert_eq!(preview(&fixture, library).items, [], "{name}");

        let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
        assert_eq!(fixture.finish(fixture.app.undo_rename(run)), [], "{name}");
        assert_eq!(tree(&fixture), files, "{name}");
        assert_eq!(heat(&fixture, library), movie, "{name}");
        fixture.scan(library);
        assert_eq!(heat(&fixture, library), movie, "{name}: after a scan");
    }
}

#[test]
fn the_preview_tells_of_an_nfo_file_that_stays_in_the_new_folder() {
    let files = &[
        ("heat.x/heat.mkv", "a"),
        ("heat.x/movie.nfo", HEAT),
        ("Heat (1995)/another.mkv", "bb"),
        ("Heat (1995)/another.nfo", OTHER),
    ];
    let (fixture, library) = merged(&Layout { name: "", files });
    assert_eq!(preview(&fixture, library).items[0].stays, [PathBuf::from("Heat (1995)/another.nfo")]);
}

/// As if the app had died after `count` operations, with all but the last `lost` of them in the journal.
fn cut_off(count: usize, lost: usize) -> Option<(Fixture, LibraryId, Tree)> {
    let (fixture, library) = merged(&OWN_VERSION);
    let files = tree(&fixture);
    let plan = preview(&fixture, library);
    let store = fixture.store();
    let run = store.begin_rename(&plan, Timestamp(1)).unwrap();
    let operations = store.rename_operations(run).unwrap();
    if count > operations.len() || lost > count {
        return None;
    }
    let path = |path: &PathBuf| fixture.path("Movies").join(path);
    for (index, operation) in operations.iter().enumerate().take(count) {
        match &operation.operation {
            RenameOperation::CreateFolder { path: folder } => fs::create_dir(path(folder)).unwrap(),
            RenameOperation::Move { from, to } => fs::rename(path(from), path(to)).unwrap(),
            RenameOperation::RemoveEmptyFolder { path: folder } => fs::remove_dir(path(folder)).unwrap(),
            RenameOperation::Trash { .. } => unreachable!("nothing is unwanted"),
        }
        if index < count - lost {
            store.note_rename_operation(operation.id, true).unwrap();
        }
    }
    drop(store);
    Some((fixture.reopen(), library, files))
}

#[test]
fn a_rename_that_was_cut_off_anywhere_is_undone_completely() {
    for lost in 0..2 {
        for (count, (fixture, library, files)) in (lost..).map_while(|count| Some((count, cut_off(count, lost)?))) {
            let folder = PathBuf::from("heat.1995.x264");
            let run = wait(fixture.app.interrupted_renames()).unwrap()[0].id;
            assert_eq!(fixture.finish(fixture.app.undo_rename(run)), [], "{count}, {lost} lost");
            assert_eq!(tree(&fixture), files, "{count}, {lost} lost");
            assert_eq!(heat(&fixture, library).folder, folder, "{count}, {lost} lost");
            let state = wait(fixture.app.rename_runs()).unwrap()[0].state;
            assert_eq!(state, RenameRunState::Undone, "{count}, {lost} lost");
        }
    }
}

#[test]
fn a_rename_that_was_cut_off_and_is_kept_hides_no_file() {
    let mut has_hidden = false;
    for lost in 0..2 {
        for (count, (fixture, library, files)) in (lost..).map_while(|count| Some((count, cut_off(count, lost)?))) {
            let is_hidden = |path: &String| path.contains(DETOUR_PREFIX);
            has_hidden |= tree(&fixture).keys().any(is_hidden);
            let run = wait(fixture.app.interrupted_renames()).unwrap()[0].id;
            wait(fixture.app.keep_rename(run)).unwrap();
            let kept = tree(&fixture);
            assert!(!kept.keys().any(is_hidden), "{count}, {lost} lost: {kept:?}");
            assert_eq!(kept.len(), files.len(), "{count}, {lost} lost");
            fixture.scan(library);
            for path in paths(&heat(&fixture, library)) {
                assert!(kept.contains_key(path.to_str().unwrap()), "{count}, {lost} lost: {path:?}");
            }
            // It can still be undone.
            assert_eq!(fixture.finish(fixture.app.undo_rename(run)), [], "{count}, {lost} lost");
            assert_eq!(tree(&fixture), files, "{count}, {lost} lost");
        }
    }
    assert!(has_hidden, "the plan has no detour");
}

/// Only a volume that tells upper from lower case can have these folders: run the tests with `TMPDIR` on one.
#[test]
fn a_scan_keeps_the_movie_in_its_folder_beside_one_in_another_case() {
    let files =
        &[("Heat/heat.mkv", "a"), ("Heat/movie.nfo", HEAT), ("heat/another.mkv", "bb"), ("heat/movie.nfo", OTHER)];
    if movies_in(files).0.files("Movies").len() < files.len() {
        return;
    }
    let (fixture, library) = merged(&Layout { name: "both cases", files });
    for new in ["heat/another.de.srt", "Heat/heat.de.srt"] {
        fixture.write(&format!("Movies/{new}"), "text");
        fixture.scan(library);
        let movie = heat(&fixture, library);
        assert_eq!(movie.folder, PathBuf::from("Heat"), "after {new}");
        assert_eq!(movie.files.iter().filter(|file| file.role == mm_domain::files::FileRole::Video).count(), 2);
    }
}
