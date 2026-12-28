//! Folders whose new name differs only in case, on volumes that see no difference, like those of a Mac.
#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::{Fixture, fixture, wait};
use mm_domain::ids::{ItemRef, LibraryId, MediaFileId};
use mm_domain::library::LibraryKind;

const HEAT: &str = "<movie><title>Heat</title><year>1995</year></movie>";
const RAN: &str = "<movie><title>Ran</title><year>1985</year></movie>";

/// These tests are about volumes that see no difference. The others have their own in `merged_renames.rs`.
fn is_case_ignored() -> bool {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("a"), "").unwrap();
    folder.path().join("A").exists()
}

fn scanned(kind: LibraryKind, folder: &str, files: &[(&str, &str)]) -> (Fixture, LibraryId) {
    let fixture = fixture();
    let mut settings = wait(fixture.app.settings()).unwrap();
    let templates = &mut settings.default_profile.templates;
    "${title} (${year})".clone_into(&mut templates.movie_file);
    folder.clone_into(&mut templates.movie_folder);
    "${showTitle}".clone_into(&mut templates.show_folder);
    wait(fixture.app.save_settings(settings)).unwrap();
    for (path, content) in files {
        fixture.write(&format!("Media/{path}"), content);
    }
    let library = fixture.add_library("Media", kind);
    fixture.scan(library);
    (fixture, library)
}

/// All files with their ids, missing ones too.
fn known(fixture: &Fixture, library: LibraryId) -> Vec<(String, MediaFileId, bool)> {
    let files = fixture.store().known_files(library).unwrap().into_iter();
    let mut files: Vec<_> = files.map(|file| (file.path.to_str().unwrap().to_owned(), file.id, file.missing)).collect();
    files.sort();
    files
}

fn all(fixture: &Fixture, library: LibraryId) -> Vec<ItemRef> {
    let movies = fixture.movies(library).into_iter().map(|movie| ItemRef::Movie(movie.id));
    movies.chain(wait(fixture.app.shows(Some(library))).unwrap().iter().map(|show| ItemRef::Show(show.id))).collect()
}

/// Renames, scans, renames again and undoes; describes the first thing that is wrong.
fn round(fixture: &Fixture, library: LibraryId, items: &[ItemRef], expected: &[&str]) -> Result<(), String> {
    let (tree, before) = (fixture.files("Media"), known(fixture, library));
    let plan = wait(fixture.app.preview_rename(library, items.to_vec())).unwrap();
    let errors = fixture.finish(fixture.app.start_rename(library, plan.clone()));
    let renamed = fixture.files("Media");
    if !errors.is_empty() || renamed != expected {
        return Err(format!("renamed to {renamed:?} with {errors:?} by {plan:?}"));
    }
    let after = known(fixture, library);
    if let Some((path, ..)) = after.iter().find(|(path, ..)| !renamed.contains(path)) {
        return Err(format!("the library thinks of {path}, on the disk are {renamed:?}"));
    }
    fixture.scan(library);
    if known(fixture, library) != after {
        return Err(format!("a scan made {:?} of {after:?}", known(fixture, library)));
    }
    let again = wait(fixture.app.preview_rename(library, items.to_vec())).unwrap();
    if !again.items.is_empty() {
        return Err(format!("not done: {again:?}"));
    }
    let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
    let errors = fixture.finish(fixture.app.undo_rename(run));
    fixture.scan(library);
    if !errors.is_empty() || fixture.files("Media") != tree || known(fixture, library) != before {
        return Err(format!("undone to {:?} with {errors:?}", known(fixture, library)));
    }
    Ok(())
}

struct Case {
    name: &'static str,
    kind: LibraryKind,
    folder: &'static str,
    files: &'static [(&'static str, &'static str)],
    expected: &'static [&'static str],
}

const CASES: &[Case] = &[
    Case {
        name: "a movie in its own folder",
        kind: LibraryKind::Movies,
        folder: "${title} (${year})",
        files: &[("heat (1995)/heat.1995.mkv", "a"), ("heat (1995)/movie.nfo", HEAT)],
        expected: &["Heat (1995)/Heat (1995).mkv", "Heat (1995)/movie.nfo"],
    },
    Case {
        name: "a movie that shares its folder",
        kind: LibraryKind::Movies,
        folder: "${title} (${year})",
        files: &[
            ("heat (1995)/heat.1995.mkv", "a"),
            ("heat (1995)/heat.1995.nfo", HEAT),
            ("heat (1995)/ran.1985.mkv", "bb"),
            ("heat (1995)/ran.1985.nfo", RAN),
        ],
        expected: &[
            "Heat (1995)/Heat (1995).mkv",
            "Heat (1995)/Heat (1995).nfo",
            "Ran (1985)/Ran (1985).mkv",
            "Ran (1985)/Ran (1985).nfo",
        ],
    },
    Case {
        name: "a movie with another one in a folder inside its own",
        kind: LibraryKind::Movies,
        folder: "${title} (${year})",
        files: &[
            ("heat (1995)/heat.1995.mkv", "a"),
            ("heat (1995)/heat.1995.nfo", HEAT),
            ("heat (1995)/deep/ran.1985/ran.mkv", "bb"),
            ("heat (1995)/deep/ran.1985/movie.nfo", RAN),
        ],
        expected: &[
            "Heat (1995)/Heat (1995).mkv",
            "Heat (1995)/Heat (1995).nfo",
            "Ran (1985)/Ran (1985).mkv",
            "Ran (1985)/movie.nfo",
        ],
    },
    Case {
        name: "movies in a folder of a set",
        kind: LibraryKind::Movies,
        folder: "Crime/${title} (${year})",
        files: &[
            ("crime/heat.1995/heat.mkv", "a"),
            ("crime/heat.1995/movie.nfo", HEAT),
            ("crime/ran.1985/ran.mkv", "bb"),
            ("crime/ran.1985/movie.nfo", RAN),
        ],
        expected: &[
            "Crime/Heat (1995)/Heat (1995).mkv",
            "Crime/Heat (1995)/movie.nfo",
            "Crime/Ran (1985)/Ran (1985).mkv",
            "Crime/Ran (1985)/movie.nfo",
        ],
    },
    Case {
        name: "a season",
        kind: LibraryKind::Tv,
        folder: "",
        files: &[("Dark/season 01/Dark.S01E01.mkv", "a"), ("Dark/season 01/Dark.S01E02.mkv", "bb")],
        expected: &["Dark/Season 01/Dark - S01E01.mkv", "Dark/Season 01/Dark - S01E02.mkv"],
    },
    Case {
        name: "a season in two folders",
        kind: LibraryKind::Tv,
        folder: "",
        files: &[("Dark/season 01/Dark.S01E01.mkv", "a"), ("Dark/s1/Dark.S01E02.mkv", "bb")],
        expected: &["Dark/Season 01/Dark - S01E01.mkv", "Dark/Season 01/Dark - S01E02.mkv"],
    },
];

#[test]
fn library_and_disk_agree_after_a_rename_and_its_undo() {
    if !is_case_ignored() {
        return;
    }
    let mut wrong = Vec::new();
    for case in CASES {
        let (fixture, library) = scanned(case.kind, case.folder, case.files);
        if let Err(what) = round(&fixture, library, &all(&fixture, library), case.expected) {
            wrong.push(format!("{}: {what}", case.name));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

#[test]
fn one_episode_can_change_the_case_of_its_season() {
    if !is_case_ignored() {
        return;
    }
    let files = &[("Dark/season 01/Dark.S01E01.mkv", "a"), ("Dark/season 01/Dark.S01E02.mkv", "bb")];
    let (fixture, library) = scanned(LibraryKind::Tv, "", files);
    let first =
        fixture.store().known_files(library).unwrap().into_iter().find(|file| file.path.ends_with("Dark.S01E01.mkv"));
    let episode = first.unwrap().owners[0];
    let expected = ["Dark/Season 01/Dark - S01E01.mkv", "Dark/Season 01/Dark.S01E02.mkv"];
    round(&fixture, library, &[episode], &expected).unwrap();
}

#[test]
fn a_folder_the_library_does_not_know_gets_the_new_case() {
    if !is_case_ignored() {
        return;
    }
    let (fixture, library) =
        scanned(LibraryKind::Movies, "${title} (${year})", &[("heat.1995.mkv", "a"), ("heat.1995.nfo", HEAT)]);
    fixture.write("Media/heat (1995)/.hidden", "unknown");
    let items = all(&fixture, library);
    let plan = wait(fixture.app.preview_rename(library, items)).unwrap();
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    let after = known(&fixture, library);
    fixture.scan(library);
    assert_eq!(known(&fixture, library), after);
    assert!(fixture.files("Media").contains(&"Heat (1995)/Heat (1995).mkv".to_owned()), "{:?}", fixture.files("Media"));
}

#[test]
fn each_item_can_be_left_out_of_a_plan() {
    if !is_case_ignored() {
        return;
    }
    let case = CASES.iter().find(|case| case.name == "movies in a folder of a set").unwrap();
    for left_out in 0..2 {
        let (fixture, library) = scanned(case.kind, case.folder, case.files);
        let before = known(&fixture, library);
        let mut plan = wait(fixture.app.preview_rename(library, all(&fixture, library))).unwrap();
        plan.items.remove(left_out);
        assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
        let after = known(&fixture, library);
        assert_eq!(after.iter().map(|(path, ..)| path.clone()).collect::<Vec<_>>(), fixture.files("Media"));
        fixture.scan(library);
        assert_eq!(known(&fixture, library), after);
        let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
        assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);
        assert_eq!(known(&fixture, library), before);
    }
}

/// Earlier versions stored the new case of a folder that kept its old one.
#[test]
fn a_scan_heals_a_library_that_knows_another_case() {
    if !is_case_ignored() {
        return;
    }
    for has_twins in [false, true] {
        let (fixture, library) = scanned(LibraryKind::Movies, "", CASES[0].files);
        let mut movie = fixture.movie(library, "Heat");
        let right = known(&fixture, library);
        movie.folder = "HEAT (1995)".into();
        for file in &mut movie.files {
            file.path = movie.folder.join(file.path.file_name().unwrap());
        }
        if has_twins {
            for mut twin in fixture.movie(library, "Heat").files {
                twin.id = MediaFileId::NEW;
                twin.path = twin.path.to_str().unwrap().replace("heat (", "Heat (").into();
                twin.missing = true;
                movie.files.push(twin);
            }
        }
        fixture.store().save_movies(&[movie]).unwrap();
        fixture.scan(library);
        assert_eq!(known(&fixture, library), right, "{has_twins}");
        assert_eq!(fixture.movie(library, "Heat").folder.to_str(), Some("heat (1995)"));
    }
}

#[test]
fn a_scan_heals_a_show_that_the_library_knows_in_another_case() {
    if !is_case_ignored() {
        return;
    }
    let files = &[("Dark/season 01/Dark.S01E01.mkv", "a"), ("Dark/season 01/season01-poster.jpg", "image")];
    let (fixture, library) = scanned(LibraryKind::Tv, "", files);
    let before = known(&fixture, library);
    let folder = |name: &str| fixture.path(&format!("Media/Dark/{name}"));
    std::fs::rename(folder("season 01"), folder("Season 01")).unwrap();
    fixture.scan(library);
    let healed: Vec<_> =
        before.into_iter().map(|(path, id, missing)| (path.replace("season 01/", "Season 01/"), id, missing)).collect();
    assert_eq!(known(&fixture, library), healed);
}
