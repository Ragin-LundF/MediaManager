//! A scan of some folders stores for the titles in them what a scan of the whole library would, and nothing else.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use common::{Fixture, fixture, wait};
use mm_app::{App, Files, ScanFolder};
use mm_domain::ids::{JobId, LibraryId, Timestamp};
use mm_domain::jobs::{ErrorCode, JobState};
use mm_domain::library::LibraryKind;

const MOVIES: &[&str] = &[
    "Heat (1995)/Heat.mkv",
    "Heat (1995)/Heat.nfo",
    "Alien CD1/alien.cd1.mkv",
    "Alien CD2/alien.cd2.mkv",
    "Drama/Up (2009)/VIDEO_TS/VIDEO_TS.IFO",
    "Drama/Up (2009)/poster.jpg",
    "Drama/Big Fish (2003)/fish.mkv",
    "Drama/Tin Moon (2003).mkv",
    "Drama/Blue Hour (1957).mkv",
    "Drama/Extras/Blue Hour (1957)-making.mkv",
    "loose one (2001).mkv",
    "loose two (2002).mkv",
];
const SHOWS: &[&str] = &[
    "Dark (2017)/tvshow.nfo",
    "Dark (2017)/Season 1/Dark S01E01.mkv",
    "Dark (2017)/Season 1/Dark S01E02.mkv",
    "Dark (2017)/Season 2/Dark S02E01.mkv",
    "Kids/Lost (2004)/tvshow.nfo",
    "Kids/Lost (2004)/Lost S01E01.mkv",
    "Kids/Fargo (2014)/tvshow.nfo",
    "Kids/Fargo (2014)/Fargo S01E01.mkv",
    "loose S01E01.mkv",
];

/// `W`: writes a file, which becomes a new or changed one. `D`: deletes a file or folder. `M`: moves one.
type Change = (char, &'static str, &'static str);

fn file(fixture: &Fixture, path: &str, content: &str) {
    let path = format!("Media/{path}");
    fixture.write(&path, content);
    // The same in every library, and another one for each file, as moved files are known by it.
    let seconds = path.bytes().chain(content.bytes()).fold(0_u64, |sum, byte| sum * 31 % 100_000_007 + u64::from(byte));
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000 + seconds);
    fs::File::options().write(true).open(fixture.path(&path)).unwrap().set_modified(time).unwrap();
}

fn library(kind: LibraryKind, files: &[&str]) -> (Fixture, LibraryId) {
    let fixture = fixture();
    for path in files {
        file(&fixture, path, path);
    }
    let library = fixture.add_library("Media", kind);
    assert_eq!(fixture.scan(library), (JobState::Done, vec![]));
    (fixture, library)
}

fn change(fixture: &Fixture, changes: &[Change]) {
    for (what, path, more) in changes {
        let full = fixture.path(&format!("Media/{path}"));
        match what {
            'W' => file(fixture, path, more),
            'M' => {
                let to = fixture.path(&format!("Media/{more}"));
                fs::create_dir_all(to.parent().unwrap()).unwrap();
                fs::rename(full, to).unwrap();
            }
            _ if full.is_dir() => fs::remove_dir_all(full).unwrap(),
            _ => fs::remove_file(full).unwrap(),
        }
    }
}

/// An empty path stands for the loose files in the library folder.
fn folders(fixture: &Fixture, paths: &[&str]) -> Vec<ScanFolder> {
    let folder = |path: &&str| ScanFolder {
        path: if path.is_empty() { fixture.path("Media") } else { fixture.path("Media").join(path) },
        is_loose: path.is_empty(),
    };
    paths.iter().map(folder).collect()
}

/// Whether it found something new.
fn scan_folders(fixture: &Fixture, library: LibraryId, paths: &[&str]) -> bool {
    let job = fixture.app.start_folder_scan(library, folders(fixture, paths));
    assert_eq!(fixture.finish(job), []);
    has_news(&fixture.app, job)
}

fn has_news(app: &App, job: JobId) -> bool {
    app.jobs().iter().any(|status| status.progress.id == job && status.has_news)
}

/// Everything the library knows, without the time when titles were added. One text for each title.
fn state(fixture: &Fixture, library: LibraryId) -> Vec<String> {
    let store = fixture.store();
    let mut state = Vec::new();
    for row in fixture.movies(library) {
        let mut movie = store.movie(row.id).unwrap().unwrap();
        movie.added = Timestamp(0);
        state.push(format!("{movie:?}"));
    }
    for row in wait(fixture.app.shows(Some(library))).unwrap() {
        let mut show = store.show(row.id).unwrap().unwrap();
        show.added = Timestamp(0);
        let mut episodes = store.episodes(row.id).unwrap();
        for episode in &mut episodes {
            episode.added = Timestamp(0);
        }
        state.push(format!("{show:?} {:?} {episodes:?}", store.seasons(row.id).unwrap()));
    }
    let root = fixture.path("Media");
    let unassigned = wait(fixture.app.unassigned_videos(library)).unwrap();
    state.extend(unassigned.iter().map(|video| video.strip_prefix(&root).unwrap().display().to_string()));
    state
}

#[track_caller]
fn is_like_a_whole_scan(kind: LibraryKind, files: &[&str], changes: &[Change], wanted: &[&str]) {
    let [some, all] = [(); 2].map(|()| {
        let (fixture, library) = library(kind, files);
        change(&fixture, changes);
        (fixture, library)
    });
    assert!(scan_folders(&some.0, some.1, wanted), "{wanted:?} has no news: {changes:?}");
    all.0.scan(all.1);
    let state_of_some = state(&some.0, some.1);
    assert_eq!(state_of_some, state(&all.0, all.1), "{kind:?} {wanted:?} {changes:?}");
    some.0.scan(some.1);
    assert_eq!(state(&some.0, some.1), state_of_some, "nothing is left to find");
    assert!(!scan_folders(&some.0, some.1, wanted), "it still has news: {wanted:?} {changes:?}");
}

#[test]
fn movies_are_stored_as_by_a_whole_scan() {
    let cases: &[(&[Change], &[&str])] = &[
        (&[('W', "Heat (1995)/Heat.de.srt", "s"), ('W', "Heat (1995)/Heat.mkv", "changed")], &["Heat (1995)"]),
        (&[('M', "Heat (1995)/Heat.mkv", "Heat (1995)/movie.mkv")], &["Heat (1995)"]),
        (&[('D', "Heat (1995)", "")], &["Heat (1995)"]),
        (&[('M', "Heat (1995)", "heat (1995)")], &["Heat (1995)"]),
        (&[('D', "Alien CD2/alien.cd2.mkv", "")], &["Alien CD1"]),
        (&[('W', "Alien CD3/alien.cd3.mkv", "three")], &["Alien CD1"]),
        (&[('W', "Alien CD1/alien.cd1.srt", "s"), ('W', "Alien CD2/alien.cd2.srt", "t")], &["Alien CD2"]),
        (&[('W', "Drama/Up (2009)/VIDEO_TS/VTS_01_1.VOB", "more")], &["Drama/Up (2009)/VIDEO_TS"]),
        (&[('W', "Drama/Up (2009)/fanart.jpg", "f")], &["Drama/Up (2009)"]),
        (
            &[('W', "Drama/Extras/Blue Hour (1957)-scene.mkv", "x"), ('D', "Drama/Tin Moon (2003).mkv", "")],
            &["Drama/Extras"],
        ),
        (&[('W', "Drama/New (2020)/new.mkv", "n"), ('D', "Drama/Big Fish (2003)/fish.mkv", "")], &["Drama"]),
        (&[('W', "loose three (2003).mkv", "3"), ('D', "loose one (2001).mkv", "")], &[""]),
        // The title follows its file, also when that comes from another folder.
        (&[('M', "Drama/Big Fish (2003)", "Heat (1995)/Big Fish (2003)")], &["Heat (1995)"]),
        (&[('W', "Heat (1995)/a.txt", "a"), ('W', "Drama/Up (2009)/a.txt", "b")], &["Heat (1995)", "Drama/Up (2009)"]),
    ];
    for kind in [LibraryKind::Movies, LibraryKind::Mixed] {
        for (changes, wanted) in cases {
            is_like_a_whole_scan(kind, MOVIES, changes, wanted);
        }
    }
}

#[test]
fn series_are_stored_as_by_a_whole_scan() {
    let cases: &[(&[Change], &[&str])] = &[
        (&[('W', "Dark (2017)/Season 2/Dark S02E02.mkv", "new")], &["Dark (2017)/Season 1"]),
        (
            &[('W', "Dark (2017)/poster.jpg", "p"), ('D', "Dark (2017)/Season 1/Dark S01E02.mkv", "")],
            &["Dark (2017)/Season 2"],
        ),
        (&[('M', "Dark (2017)/Season 1/Dark S01E02.mkv", "Dark (2017)/Season 2/Dark S02E05.mkv")], &["Dark (2017)"]),
        (&[('D', "Dark (2017)", "")], &["Dark (2017)"]),
        // Without a sign of its own, all of `Kids` could be one series.
        (&[('D', "Kids/Lost (2004)/tvshow.nfo", "")], &["Kids/Lost (2004)"]),
        (&[('W', "Kids/New/tvshow.nfo", "n"), ('W', "Kids/New/New S01E01.mkv", "1")], &["Kids"]),
        (&[('W', "loose S01E02.mkv", "2")], &[""]),
    ];
    for kind in [LibraryKind::Tv, LibraryKind::Mixed] {
        for (changes, wanted) in cases {
            is_like_a_whole_scan(kind, SHOWS, changes, wanted);
        }
    }
}

#[test]
fn a_new_folder_with_one_season_is_a_whole_series() {
    let new: &[Change] = &[('W', "New/Season 1/New S01E01.mkv", "1"), ('W', "New/Season 2/New S02E01.mkv", "22")];
    for kind in [LibraryKind::Tv, LibraryKind::Mixed] {
        is_like_a_whole_scan(kind, SHOWS, new, &["New/Season 1"]);
    }
}

#[test]
fn what_lies_elsewhere_stays_as_it_is() {
    for (kind, files, wanted) in [
        (LibraryKind::Movies, MOVIES, "Drama/Big Fish (2003)"),
        (LibraryKind::Mixed, MOVIES, "Heat (1995)"),
        (LibraryKind::Tv, SHOWS, "Kids/Lost (2004)"),
        (LibraryKind::Mixed, SHOWS, "Dark (2017)"),
    ] {
        let (fixture, library) = library(kind, files);
        let before = state(&fixture, library);
        let is_wanted = |path: &&&str| path.starts_with(wanted);
        for (number, path) in files.iter().filter(|path| !is_wanted(path)).enumerate() {
            // Some are gone and some are changed, beside new ones.
            match number % 3 {
                0 => change(&fixture, &[('D', path, "")]),
                1 => file(&fixture, path, "changed"),
                _ => file(&fixture, &format!("{path}.new.mkv"), "new"),
            }
        }
        assert!(!scan_folders(&fixture, library, &[wanted]), "{wanted}");
        assert_eq!(state(&fixture, library), before, "{wanted}");
    }
}

#[test]
fn an_unreadable_neighbour_is_no_problem_of_the_folder() {
    let (fixture, library) = library(LibraryKind::Movies, MOVIES);
    std::os::unix::fs::symlink("/nowhere", fixture.path("Media/broken")).unwrap();
    assert!(!scan_folders(&fixture, library, &["Heat (1995)"]));
}

#[test]
fn ignored_folders_and_those_outside_are_not_read() {
    let (fixture, library) = library(LibraryKind::Movies, MOVIES);
    file(&fixture, "@eaDir/New (2020)/new.mkv", "n");
    fixture.write("Other (2020)/other.mkv", "o");
    let before = state(&fixture, library);
    assert!(!scan_folders(&fixture, library, &["@eaDir/New (2020)", "../Other (2020)"]));
    assert_eq!(state(&fixture, library), before);
    let outside = ScanFolder { path: fixture.path("Other (2020)"), is_loose: false };
    let job = fixture.app.start_folder_scan(library, vec![outside]);
    let label = fixture.path("Other (2020)").display().to_string();
    assert_eq!(fixture.finish(job), [(label, ErrorCode::NotFound)]);
    assert_eq!(state(&fixture, library), before);

    // A marker above the folder counts as in a whole scan, but only for the folder.
    file(&fixture, "Drama/.nomedia", "");
    assert!(scan_folders(&fixture, library, &["Drama/Up (2009)"]));
    let missing: Vec<PathBuf> = fixture
        .movies(library)
        .iter()
        .flat_map(|row| fixture.store().movie(row.id).unwrap().unwrap().files)
        .filter(|file| file.missing)
        .map(|file| file.path)
        .collect();
    assert!(missing.len() == 2 && missing.iter().all(|path| path.starts_with("Drama/Up (2009)")), "{missing:?}");
}

#[test]
fn a_drive_that_is_away_makes_nothing_missing() {
    let (fixture, library) = library(LibraryKind::Movies, MOVIES);
    let before = state(&fixture, library);
    fs::rename(fixture.path("Media"), fixture.path("away")).unwrap();
    let job = fixture.app.start_folder_scan(library, folders(&fixture, &["Heat (1995)"]));
    let root = fixture.path("Media").display().to_string();
    assert_eq!(fixture.finish(job), [(root, ErrorCode::NotFound)]);
    assert_eq!((state(&fixture, library), wait(fixture.app.offline_roots()).unwrap().len()), (before, 1));

    // Back again: whatever happened to it meanwhile is found as well.
    fs::rename(fixture.path("away"), fixture.path("Media")).unwrap();
    file(&fixture, "New (2020)/new.mkv", "n");
    let again = fixture.app.retry_job(job, Files::AppOnly).unwrap();
    assert_eq!((fixture.finish(again), has_news(&fixture.app, again)), (vec![], true));
    let status = fixture.app.jobs().into_iter().find(|status| status.progress.id == again).unwrap();
    assert_eq!(status.folders, folders(&fixture, &["Heat (1995)"]));
    assert!(wait(fixture.app.offline_roots()).unwrap().is_empty());
    assert!(fixture.titles(library).contains(&"New".to_owned()));
}

/// Whichever of the two folders of the library is scanned first.
#[test]
fn a_title_that_moved_to_another_library_folder_comes_along() {
    for names in [["One", "Two"], ["Two", "One"]] {
        for is_whole in [false, true] {
            let fixture = fixture();
            fixture.write("One/Heat (1995)/Heat.mkv", "a video");
            fixture.write("One/Ran (1985)/Ran.mkv", "another one");
            fixture.write("Two/Up (2009)/Up.mkv", "the third");
            let roots = names.map(|name| fixture.path(name));
            let new = common::library("Movies", LibraryKind::Movies, &[&roots[0], &roots[1]]);
            let library = wait(fixture.app.save_library(new)).unwrap();
            fixture.scan(library);
            let mut heat = fixture.movie(library, "Heat");
            heat.metadata.plot = Some("Mine".to_owned());
            fixture.store().save_movies(std::slice::from_ref(&heat)).unwrap();

            fs::create_dir(fixture.path("Two/Drama")).unwrap();
            fs::rename(fixture.path("One/Heat (1995)"), fixture.path("Two/Drama/Heat (1995)")).unwrap();
            if !is_whole {
                let folder = ScanFolder { path: fixture.path("Two/Drama"), is_loose: false };
                assert_eq!(fixture.finish(fixture.app.start_folder_scan(library, vec![folder])), []);
            }
            fixture.scan(library);
            let after = fixture.movie(library, "Heat");
            assert_eq!((after.id, &after.metadata.plot), (heat.id, &heat.metadata.plot), "{names:?} {is_whole}");
            assert!(after.files.len() == 1 && !after.files[0].missing, "{:?}", after.files);
            assert_eq!(fixture.movies(library).len(), 3);

            // A drive that is away has lost nothing, also when a copy turns up.
            fs::rename(fixture.path("One"), fixture.path("Away")).unwrap();
            fixture.write("Two/Copy/Ran (1985).mkv", "another one");
            let time = fs::metadata(fixture.path("Away/Ran (1985)/Ran.mkv")).unwrap().modified().unwrap();
            let copy = fs::File::options().write(true).open(fixture.path("Two/Copy/Ran (1985).mkv")).unwrap();
            copy.set_modified(time).unwrap();
            fixture.scan(library);
            assert_eq!(fixture.movies(library).iter().filter(|movie| movie.title == "Ran").count(), 2);
        }
    }
}

#[test]
fn a_version_that_left_its_movie_is_one_of_its_own() {
    let (fixture, library) =
        library(LibraryKind::Movies, &["A/Heat (1995)/Heat - 1080p.mkv", "A/Heat (1995)/Heat - 2160p.mkv"]);
    let heat = fixture.movie(library, "Heat");
    assert_eq!(heat.files.len(), 2);
    change(&fixture, &[('M', "A/Heat (1995)/Heat - 2160p.mkv", "B/Heat 4K (1995)/Heat.mkv")]);
    scan_folders(&fixture, library, &["A/Heat (1995)"]);
    fixture.scan(library);
    let stored = fixture.store().movie(heat.id).unwrap().unwrap();
    assert_eq!(stored.folder, std::path::Path::new("A/Heat (1995)"));
    assert_eq!(fixture.movies(library).len(), 2);
}

#[test]
fn merged_versions_in_several_folders_are_read_together() {
    let (fixture, library) = library(LibraryKind::Movies, MOVIES);
    let [heat, fish] = ["Heat", "Big Fish"].map(|title| fixture.movie(library, title).id);
    fixture.finish(fixture.app.start_merge(library, heat, vec![fish]));
    file(&fixture, "Drama/Big Fish (2003)/fish.srt", "s");
    scan_folders(&fixture, library, &["Heat (1995)"]);
    let files = fixture.movie(library, "Heat").files;
    assert!(files.iter().any(|file| file.path.ends_with("fish.srt")) && files.iter().all(|file| !file.missing));
    assert!(wait(fixture.app.movie(fish)).unwrap().is_none());
}

/// Random changes in one folder. The seed of a failure is in its message.
#[test]
#[ignore = "takes minutes"]
fn random_changes_are_stored_as_by_a_whole_scan() {
    let mut seed = 1_u64;
    let mut random = move |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(seed >> 33).unwrap() % below
    };
    let names =
        ["Heat", "Alien (1979)", "CD1", "CD2", "Season 1", "Season 2", "Extras", "Dark", "Dark CD1", "Dark CD2"];
    let files = [
        "Heat.mkv",
        "Dark S01E01.mkv",
        "Dark S01E02.mkv",
        "movie.mkv",
        "tvshow.nfo",
        "poster.jpg",
        "a.cd1.mkv",
        "a.cd2.mkv",
        "readme.txt",
    ];
    for round in 0..400 {
        let kind = [LibraryKind::Movies, LibraryKind::Tv, LibraryKind::Mixed][round % 3];
        let mut path = |depth: usize| {
            let mut path: Vec<&str> = (0..random(depth + 1)).map(|_| names[random(names.len())]).collect();
            path.push(files[random(files.len())]);
            path.join("/")
        };
        let before: Vec<String> = (0..12).map(|_| path(3)).collect();
        let changes: Vec<String> = (0..4).map(|_| path(2)).collect();
        let wanted = names[random(names.len())];
        let kinds: Vec<usize> = (0..4).map(|_| random(2)).collect();
        let [some, all] = [(); 2].map(|()| {
            let before: Vec<&str> = before.iter().map(String::as_str).collect();
            let (fixture, library) = library(kind, &before);
            for (path, kind) in changes.iter().zip(&kinds) {
                let path = format!("{wanted}/{path}");
                if *kind == 0 {
                    file(&fixture, &path, "changed");
                } else if fixture.path(&format!("Media/{path}")).exists() {
                    change(&fixture, &[('D', Box::leak(path.into_boxed_str()), "")]);
                }
            }
            (fixture, library)
        });
        scan_folders(&some.0, some.1, &[wanted]);
        all.0.scan(all.1);
        let context = format!("round {round}, {kind:?}, {wanted}: {before:#?} then {changes:#?} {kinds:?}");
        assert_eq!(state(&some.0, some.1), state(&all.0, all.1), "{context}");
    }
}
