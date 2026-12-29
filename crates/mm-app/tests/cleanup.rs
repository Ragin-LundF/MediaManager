//! Leftovers of deleted videos: what is found, what never is, and that only this goes.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime};

use common::{Fixture, fixture, library, wait};
use mm_app::{FileChangeKind, Leftover, LeftoverKind, Leftovers, Look, WritePreview};
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::{ErrorCode, JobState};
use mm_domain::library::LibraryKind;

const DAY: Duration = Duration::from_hours(24);

/// In two days: all files of a test are old by then.
fn later() -> SystemTime {
    SystemTime::now() + 2 * DAY
}

fn look(fixture: &Fixture, library: LibraryId) -> Leftovers {
    wait(fixture.app.find_leftovers(vec![library], Look::at(later()))).unwrap().unwrap()
}

fn paths(found: &[Leftover]) -> Vec<String> {
    found.iter().map(|leftover| format!("{:?} {}", leftover.kind, leftover.path.display())).collect()
}

/// A library `Movies` or `Shows` with these files, scanned. A path with a slash at its end is a folder.
fn scanned(name: &str, files: &[&str]) -> (Fixture, LibraryId) {
    let fixture = fixture();
    put(&fixture, name, files);
    let kind = if name == "Shows" { LibraryKind::Tv } else { LibraryKind::Movies };
    let library = fixture.add_library(name, kind);
    fixture.scan(library);
    (fixture, library)
}

/// Each file has a size of its own, so that none is taken for another one that moved.
fn put(fixture: &Fixture, name: &str, files: &[&str]) {
    for (index, file) in files.iter().enumerate() {
        if file.ends_with('/') {
            fs::create_dir_all(fixture.path(&format!("{name}/{file}"))).unwrap();
        } else {
            fixture.write(&format!("{name}/{file}"), &"x".repeat(index + 1));
        }
    }
}

#[track_caller]
fn finds(name: &str, files: &[&str], expected: &[&str]) {
    let (fixture, library) = scanned(name, files);
    assert_eq!(paths(&look(&fixture, library).found), expected);
}

fn unwanted(fixture: &Fixture, patterns: &[&str]) {
    let patterns = patterns.iter().map(|pattern| (*pattern).to_owned()).collect();
    fixture.change_profile(|profile| profile.templates.unwanted_files = patterns);
}

#[test]
fn what_a_deleted_film_leaves_is_found() {
    finds(
        "Movies",
        &[
            "Heat (1995)/Heat (1995).mkv",
            "Heat (1995)/empty in a title/",
            "Up (2009)/movie.nfo",
            "Up (2009)/poster.jpg",
            "Up (2009)/Up (2009).jpg",
            "Up (2009)/extrafanart/fanart1.jpg",
            "Up (2009)/Subs/up.idx",
            "Up (2009)/Subs/up.sub",
            "Up (2009)/.actors/Ed Asner.jpg",
            "Up (2009)/.DS_Store",
            "Old/Nothing/Thumbs.db",
            "Old/Nothing/@eaDir/poster.jpg@SynoEAStream",
            "Old/Nothing/deeper/",
        ],
        &["EmptyFolder Heat (1995)/empty in a title", "EmptyFolder Old", "NoVideo Up (2009)"],
    );
}

#[test]
fn a_folder_with_anything_else_stays() {
    // Beside an NFO file, each of these keeps the folder.
    let keep = [
        "film.mkv",
        "film.strm",
        "film.iso",
        "film.hevc",
        "song.mp3",
        "notes.txt",
        "film.mkv.part",
        "film.mkv.crdownload",
        "no extension",
        ".hidden",
        ".hidden.jpg",
        ".mm-write-abcdef.tmp",
        ".mm-write-abcdef.nfo",
        "holiday.jpg",
        "movieset-poster.jpg",
        ".tmmignore",
        ".nomedia",
        "VIDEO_TS/VIDEO_TS.IFO",
        "VIDEO_TS/",
        "VTS_01_0.BUP",
        "deep/er/film.avi",
        "Extras/making of.mkv",
        ".hidden folder/a.nfo",
        "#recycle/a.nfo",
        "@eaDir/film.mkv",
        "@eaDir/SYNO.mp3",
        ".@__thumb/own.txt",
        ".actors/list.txt",
    ];
    let mut files = Vec::new();
    for (index, file) in keep.iter().enumerate() {
        files.extend([format!("{index:02}/movie.nfo"), format!("{index:02}/{file}")]);
    }
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    // Not scanned, so nothing but the look itself keeps them.
    let fixture = fixture();
    put(&fixture, "Movies", &files);
    fixture.write_bytes("Movies/fork/movie.nfo", b"a");
    fixture.write_bytes("Movies/fork/._movie.nfo", &vec![0; 100_000]);
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    let found = look(&fixture, library).found;
    // What is empty may still go by itself, but not a folder of a disc.
    assert_eq!(paths(&found), Vec::<String>::new());
}

#[test]
fn files_of_the_last_day_keep_their_folder() {
    let (fixture, library) = scanned("Movies", &["Up (2009)/movie.nfo", "New/"]);
    let at = |now| paths(&wait(fixture.app.find_leftovers(vec![library], Look::at(now))).unwrap().unwrap().found);
    assert_eq!(at(SystemTime::now()), Vec::<String>::new());
    assert_eq!(at(later()), ["EmptyFolder New", "NoVideo Up (2009)"]);
    // A wrong clock of a camera or a NAS.
    let nfo = File::options().write(true).open(fixture.path("Movies/Up (2009)/movie.nfo")).unwrap();
    nfo.set_modified(SystemTime::now() + 90 * DAY).unwrap();
    assert_eq!(at(later()), ["EmptyFolder New"]);
}

#[test]
fn a_title_that_the_library_has_keeps_its_folders() {
    let files = [
        "Heat (1995)/Heat (1995).mkv",
        "Heat (1995)/movie.nfo",
        "Heat (1995)/extrafanart/fanart1.jpg",
        "Heat (1995)/art/poster.jpg",
        "Up (2009)/Up (2009).mkv",
        "Up (2009)/movie.nfo",
        "Up (2009)/poster.jpg",
    ];
    let (fixture, library) = scanned("Movies", &files);
    fs::remove_file(fixture.path("Movies/Up (2009)/Up (2009).mkv")).unwrap();
    assert_eq!(paths(&look(&fixture, library).found), Vec::<String>::new(), "the library still knows the video");
    fixture.scan(library);
    let found = look(&fixture, library).found;
    assert_eq!(paths(&found), ["NoVideo Up (2009)"]);
    assert_eq!(found[0].files(), 2);

    // Without a scan, the folder of the film itself says enough.
    let plain = common::fixture();
    put(&plain, "Movies", &files[..4]);
    let library = plain.add_library("Movies", LibraryKind::Movies);
    assert_eq!(paths(&look(&plain, library).found), Vec::<String>::new());
}

#[test]
fn a_series_keeps_its_folders_until_all_episodes_are_gone() {
    let (fixture, library) = scanned(
        "Shows",
        &[
            "Dark/tvshow.nfo",
            "Dark/Season 1/Dark - S01E01.mkv",
            "Dark/Season 1/Dark - S01E01.nfo",
            "Dark/Season 2/Dark - S02E01.mkv",
            "Dark/Season 2/Dark - S02E01.nfo",
            "Dark/Season 2/Dark - S02E01-thumb.jpg",
            "Lost/Season 1/Lost - S01E01.mkv",
        ],
    );
    let remove = |season: u8| {
        fs::remove_file(fixture.path(&format!("Shows/Dark/Season {season}/Dark - S0{season}E01.mkv"))).unwrap();
        fixture.scan(library);
        paths(&look(&fixture, library).found)
    };
    assert_eq!(remove(2), Vec::<String>::new());
    assert_eq!(remove(1), ["NoVideo Dark"]);

    // The season of a series that no scan has found yet.
    let plain = common::fixture();
    put(&plain, "Shows", &["Dark/Season 1/Dark - S01E01.mkv", "Dark/Season 2/Dark - S02E01.nfo"]);
    let library = plain.add_library("Shows", LibraryKind::Tv);
    assert_eq!(paths(&look(&plain, library).found), Vec::<String>::new());
}

#[test]
fn samples_need_their_film_beside_them() {
    let fixture = fixture();
    let sizes = [
        ("Heat (1995)/Heat.1995.mkv", 5000),
        ("Heat (1995)/sample.mkv", 1000),
        ("Up (2009)/up-grp.mkv", 5000),
        ("Up (2009)/up-grp-sample.mkv", 1000),
        ("Big (1988)/Big (1988).mkv", 5000),
        ("Big (1988)/Sample/rls-big.mkv", 900),
        // Too large.
        ("Alien (1979)/Alien (1979).mkv", 4999),
        ("Alien (1979)/alien-sample.mkv", 1000),
        // Alone.
        ("Gone/gone-sample.mkv", 10),
        ("Gone/movie.nfo", 10),
        // A film with this name, also with a second version.
        ("Sample (2010)/Sample.mkv", 100),
        ("Sample (2010)/Sample.1080p.mkv", 9000),
        ("Free Sample (2012)/Free Sample.mkv", 100),
        ("Free Sample (2012)/Free Sample.1080p.mkv", 9000),
        // Several films in one folder: which one is it from?
        ("Action/Jaws (1975).mkv", 9000),
        ("Action/Duel (1971).mkv", 9500),
        ("Action/sample.mkv", 100),
        ("Action/Jaws (1975)-sample.mkv", 101),
        // Not only a sample.
        ("Tron (1982)/Tron (1982).mkv", 9001),
        ("Tron (1982)/Sample/tron.mkv", 100),
        ("Tron (1982)/Sample/movie.nfo", 100),
        // The film lies directly in the library.
        ("Sample/Sample.mkv", 99),
        ("Zulu (1964).mkv", 9002),
    ];
    for (path, size) in sizes {
        fixture.write(&format!("Movies/{path}"), &"x".repeat(size));
    }
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    let expected = [
        "Sample Action/Jaws (1975)-sample.mkv",
        "Sample Big (1988)/Sample",
        "Sample Heat (1995)/sample.mkv",
        "Sample Up (2009)/up-grp-sample.mkv",
    ];
    let found = look(&fixture, library).found;
    assert_eq!(paths(&found), expected);

    // The film is gone before the sample goes.
    fs::remove_file(fixture.path("Movies/Heat (1995)/Heat.1995.mkv")).unwrap();
    let errors = fixture.finish(fixture.app.start_cleanup(found));
    assert_eq!(errors, [("Heat (1995)/sample.mkv".to_owned(), ErrorCode::Changed)]);
    assert_eq!(fixture.world.trash(), ["Jaws (1975)-sample.mkv", "Sample", "up-grp-sample.mkv"]);
}

#[test]
fn unwanted_files_follow_the_list_and_never_hit_media() {
    let (fixture, library) = scanned(
        "Movies",
        &[
            "Heat (1995)/Heat (1995).mkv",
            "Heat (1995)/poster.jpg",
            "Heat (1995)/song.flac",
            "Heat (1995)/film.h265",
            "Heat (1995)/www.txt",
            "Heat (1995)/.hidden.txt",
            "Heat (1995)/.mm-write-abcdef.tmp",
            "Heat (1995)/film.mkv.part",
            "Heat (1995)/deep/site.url",
            "Disc/VIDEO_TS/VIDEO_TS.IFO",
            "Disc/read me.txt",
            "Mine/.nomedia",
            "Mine/read me.txt",
        ],
    );
    assert_eq!(paths(&look(&fixture, library).found), Vec::<String>::new(), "the list is empty");
    unwanted(&fixture, &["*"]);
    assert_eq!(
        paths(&look(&fixture, library).found),
        ["Unwanted Heat (1995)/deep/site.url", "Unwanted Heat (1995)/www.txt"]
    );
    // A film that no scan has found yet.
    fixture.write("Movies/Heat (1995)/New (2020).mkv", "a new film");
    assert_eq!(paths(&look(&fixture, library).found), Vec::<String>::new());
}

#[cfg(unix)]
#[test]
fn links_are_not_followed_and_what_they_lead_to_stays() {
    use std::os::unix::fs::symlink;
    let fixture = fixture();
    put(
        &fixture,
        "Movies",
        &[
            "Heat (1995)/Heat (1995).mkv",
            "art/heat/fanart1.jpg",
            "art/heat/poster.jpg",
            "spare/movie.nfo",
            "linked nfo/movie.nfo",
            "with a link/movie.nfo",
            "empty target/",
        ],
    );
    put(&fixture, "elsewhere", &["old/movie.nfo", "empty/"]);
    for (target, link) in [
        ("../art/heat", "Heat (1995)/extrafanart"),
        ("../linked nfo/movie.nfo", "Heat (1995)/movie.nfo"),
        ("../../elsewhere/empty", "with a link/empty"),
        ("../elsewhere", "way out"),
        ("empty target", "way to nothing"),
    ] {
        symlink(target, fixture.path(&format!("Movies/{link}"))).unwrap();
    }
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    assert_eq!(paths(&look(&fixture, library).found), ["NoVideo spare"]);

    // The link is in a library that is not looked at.
    put(&fixture, "Second", &["old/poster.jpg", "old/movie.nfo", "older/movie.nfo"]);
    fs::create_dir(fixture.path("Movies/Heat (1995)/art")).unwrap();
    symlink(fixture.path("Second/old/poster.jpg"), fixture.path("Movies/Heat (1995)/poster.jpg")).unwrap();
    fixture.scan(library);
    let second = fixture.add_library("Second", LibraryKind::Movies);
    assert_eq!(paths(&look(&fixture, second).found), ["NoVideo older"]);
}

#[test]
fn folders_of_sets_and_other_libraries_stay() {
    let (fixture, movies, _) = common::with_info_folder("Movies/Sets");
    fixture.write("Movies/Sets/Old Collection/movie.nfo", "n");
    fixture.write("Movies/Old/movie.nfo", "n");
    assert_eq!(paths(&look(&fixture, movies).found), ["NoVideo Old"]);

    // The folders of the sets lie between those of the movies.
    let mut library = wait(fixture.app.libraries()).unwrap().remove(0);
    library.set_info_folder = Some(fixture.path("Movies"));
    wait(fixture.app.save_library(library)).unwrap();
    fixture.write("Movies/New Collection/movie.nfo", "n");
    assert_eq!(paths(&look(&fixture, movies).found), ["NoVideo Sets/Old Collection"]);

    let music = fixture.add_library("Music", LibraryKind::Music);
    fixture.write("Music/Old/cover.jpg", "c");
    assert_eq!(paths(&look(&fixture, music).found), Vec::<String>::new());
}

#[cfg(unix)]
#[test]
fn a_library_inside_of_a_folder_keeps_it() {
    let (fixture, movies) = scanned("Movies", &["Shelf/movie.nfo", "Shelf/Inner/", "Outer/movie.nfo"]);
    fixture.add_library("Elsewhere", LibraryKind::Tv);
    let found = look(&fixture, movies).found;
    assert_eq!(paths(&found), ["NoVideo Outer", "NoVideo Shelf"]);
    // The app refuses such libraries, but a folder can become a link later.
    fs::remove_dir(fixture.path("Elsewhere")).unwrap();
    std::os::unix::fs::symlink(fixture.path("Movies/Shelf/Inner"), fixture.path("Elsewhere")).unwrap();
    assert_eq!(paths(&look(&fixture, movies).found), ["NoVideo Outer"]);
    let errors = fixture.finish(fixture.app.start_cleanup(found));
    assert_eq!(errors, [("Shelf".to_owned(), ErrorCode::Changed)]);
    assert_eq!(fixture.world.trash(), ["Outer"]);
}

#[test]
fn a_drive_that_is_away_has_no_leftovers() {
    let fixture = fixture();
    // Files with the size and time of one on the drive could be reached by a link from there.
    fixture.write("One/Up (2009)/movie.nfo", "of its own size");
    put(&fixture, "Two", &["Heat (1995)/Heat (1995).mkv", "Old/movie.nfo"]);
    let roots = [fixture.path("One"), fixture.path("Two")];
    let both = library("Both", LibraryKind::Movies, &[&roots[0], &roots[1]]);
    let both = wait(fixture.app.save_library(both)).unwrap();
    fixture.scan(both);
    let found = look(&fixture, both).found;
    assert_eq!(paths(&found), ["NoVideo Up (2009)", "NoVideo Old"]);

    fs::rename(&roots[1], fixture.path("away")).unwrap();
    let is_away = |found: &Leftovers| found.away == [roots[1].clone()] && paths(&found.found) == ["NoVideo Up (2009)"];
    let now = look(&fixture, both);
    assert!(is_away(&now), "{now:?}");
    // An empty folder is what an unmounted drive leaves, perhaps with a file of the system.
    fs::create_dir(&roots[1]).unwrap();
    fixture.write("Two/.DS_Store", "s");
    assert!(is_away(&look(&fixture, both)));
    let left = wait(fixture.app.remaining_leftovers(found.clone())).unwrap();
    assert_eq!(left.len(), 1, "the folder is there, the leftover is not");
    let errors = fixture.finish(fixture.app.start_cleanup(found));
    assert_eq!(errors, [("Old".to_owned(), ErrorCode::NotFound)]);
    assert_eq!(fixture.world.trash(), ["Up (2009)"]);

    // Known as offline since the last scan: also when something is there again.
    fixture.scan(both);
    fs::remove_dir_all(&roots[1]).unwrap();
    fs::rename(fixture.path("away"), &roots[1]).unwrap();
    assert_eq!(look(&fixture, both).away, [roots[1].clone()]);
}

#[test]
fn an_empty_folder_in_which_the_library_knows_files_stays() {
    // As the mount point of a drive that is away.
    let (fixture, library) =
        scanned("Movies", &["Disk 2/Heat (1995)/Heat (1995).mkv", "Disk 2/Heat (1995)/movie.nfo", "Up/a.mkv"]);
    fs::remove_dir_all(fixture.path("Movies/Disk 2/Heat (1995)")).unwrap();
    assert_eq!(paths(&look(&fixture, library).found), Vec::<String>::new());
    fixture.scan(library);
    assert_eq!(paths(&look(&fixture, library).found), Vec::<String>::new());
    fixture.write("Movies/Disk 2/.DS_Store", "s");
    assert_eq!(paths(&look(&fixture, library).found), Vec::<String>::new());
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_stays_with_those_around_it() {
    use std::os::unix::fs::PermissionsExt;
    let (fixture, library) = scanned("Movies", &["Old/movie.nfo", "Old/locked/", "Up/movie.nfo"]);
    let set = |mode| {
        fs::set_permissions(fixture.path("Movies/Old/locked"), fs::Permissions::from_mode(mode)).unwrap();
    };
    set(0o000);
    let found = paths(&look(&fixture, library).found);
    set(0o755);
    assert_eq!(found, ["NoVideo Up"]);
}

#[test]
fn names_count_as_the_same_in_any_case_and_unicode_form() {
    let (fixture, library) = scanned("Movies", &["B\u{fc}cher/film.mkv", "B\u{fc}cher/movie.nfo"]);
    fs::remove_file(fixture.path("Movies/B\u{fc}cher/film.mkv")).unwrap();
    // The library still knows the video in it, by the other name.
    fs::rename(fixture.path("Movies/B\u{fc}cher"), fixture.path("Movies/on the way")).unwrap();
    fs::rename(fixture.path("Movies/on the way"), fixture.path("Movies/BU\u{308}CHER")).unwrap();
    assert_eq!(paths(&look(&fixture, library).found), Vec::<String>::new());
}

const LEFT: [&str; 4] = ["Up (2009)/movie.nfo", "Up (2009)/art/poster.jpg", "Up (2009)/art/", "New/"];

#[test]
fn a_folder_goes_as_a_whole_and_only_what_was_picked() {
    let (fixture, library) = scanned("Movies", &[&LEFT[..], &["Old/movie.nfo"]].concat());
    let mut found = look(&fixture, library).found;
    assert_eq!(paths(&found), ["EmptyFolder New", "NoVideo Old", "NoVideo Up (2009)"]);
    found.remove(1);
    let preview = WritePreview::default();
    wait(fixture.app.preview_cleanup(found.clone(), preview.clone())).unwrap();
    let shown: Vec<_> = preview.changes().into_iter().map(|change| (change.path, change.kind)).collect();
    assert_eq!(shown, ["New", "Up (2009)"].map(|path| (path.into(), FileChangeKind::Trashed)));
    assert_eq!((preview.done(), fixture.world.trash().len()), (2, 0));

    assert_eq!(fixture.finish(fixture.app.start_cleanup(found.clone())), []);
    assert_eq!(fixture.world.trash(), ["New", "Up (2009)"]);
    assert_eq!(fixture.files("Movies"), ["Old/movie.nfo"]);
    assert_eq!(wait(fixture.app.remaining_leftovers(found)).unwrap().len(), 0);
}

type Change<'a> = (&'a str, &'a dyn Fn(&Fixture));

#[test]
fn what_changed_since_the_look_stays_and_is_reported() {
    let changes: [Change; 6] = [
        ("a film", &|fixture| fixture.write("Movies/Up (2009)/Up (2009).mkv", "film")),
        ("a small image, deep inside", &|fixture| fixture.write("Movies/Up (2009)/art/banner.jpg", "b")),
        ("another size", &|fixture| fixture.write("Movies/Up (2009)/movie.nfo", "longer than before")),
        ("another time", &|fixture| {
            let nfo = File::options().write(true).open(fixture.path("Movies/Up (2009)/movie.nfo")).unwrap();
            nfo.set_modified(SystemTime::now() - DAY).unwrap();
        }),
        ("a file less", &|fixture| fs::remove_file(fixture.path("Movies/Up (2009)/art/poster.jpg")).unwrap()),
        ("a system file", &|fixture| fixture.write("Movies/Up (2009)/art/.DS_Store", "s")),
    ];
    let (fixture, library) = scanned("Movies", &LEFT);
    for (what, change) in changes {
        let found = look(&fixture, library).found;
        change(&fixture);
        let before = fixture.files("Movies");
        let picked = found.into_iter().filter(|leftover| leftover.kind == LeftoverKind::NoVideo).collect::<Vec<_>>();
        assert_eq!(picked.len(), 1, "{what}");
        let preview = WritePreview::default();
        wait(fixture.app.preview_cleanup(picked.clone(), preview.clone())).unwrap();
        assert!(preview.is_empty(), "{what}");
        let errors = fixture.finish(fixture.app.start_cleanup(picked));
        assert_eq!(errors, [("Up (2009)".to_owned(), ErrorCode::Changed)], "{what}");
        assert_eq!((fixture.files("Movies"), fixture.world.trash().len()), (before, 0), "{what}");
        let _ = fs::remove_file(fixture.path("Movies/Up (2009)/Up (2009).mkv"));
    }

    // A file in an empty folder.
    let found = look(&fixture, library).found;
    fixture.write("Movies/New/film.mkv", "film");
    let errors = fixture.finish(fixture.app.start_cleanup(found));
    assert_eq!(errors, [("New".to_owned(), ErrorCode::Changed)]);
    assert_eq!(fixture.files("Movies"), ["New/film.mkv"]);
}

#[test]
fn a_file_that_the_library_knew_is_missing_afterwards() {
    let (fixture, library) =
        scanned("Movies", &["Heat (1995)/Heat (1995).mkv", "Heat (1995)/www.txt", "Up/Up.mkv", "Up/movie.nfo"]);
    unwanted(&fixture, &["*.txt"]);
    fs::remove_file(fixture.path("Movies/Up/Up.mkv")).unwrap();
    fixture.scan(library);
    let found = look(&fixture, library).found;
    assert_eq!(paths(&found), ["NoVideo Up", "Unwanted Heat (1995)/www.txt"]);
    assert_eq!(fixture.finish(fixture.app.start_cleanup(found)), []);
    let after = known(&fixture, library);
    let expected = |path: &Path| path != Path::new("Heat (1995)/Heat (1995).mkv");
    assert!(after.len() > 1 && after.iter().all(|(path, missing)| *missing == expected(path)), "{after:?}");
    fixture.scan(library);
    assert_eq!(known(&fixture, library), after, "a scan has nothing to add");
}

#[test]
fn a_drive_without_a_trash_keeps_everything_unless_the_user_agreed() {
    let (fixture, library) = scanned("Movies", &LEFT);
    let found = look(&fixture, library).found;
    fixture.world.lose_trash();
    let errors = fixture.finish(fixture.app.start_cleanup(found.clone()));
    let refused = |path: &str| (path.to_owned(), ErrorCode::TrashFailed);
    assert_eq!(errors, [refused("New"), refused("Up (2009)")]);
    assert_eq!(fixture.files("Movies").len(), 2);

    fixture.change_all_settings(|settings| settings.delete_without_trash = true);
    assert_eq!(fixture.finish(fixture.app.start_cleanup(found)), []);
    assert_eq!(fs::read_dir(fixture.path("Movies")).unwrap().count(), 0);
}

#[test]
fn a_full_trash_stops_nothing_but_what_does_not_fit() {
    let (fixture, library) = scanned("Movies", &LEFT);
    let found = look(&fixture, library).found;
    fixture.world.limit_trash(1);
    let errors = fixture.finish(fixture.app.start_cleanup(found));
    assert_eq!(errors, [("Up (2009)".to_owned(), ErrorCode::TrashFailed)]);
    assert_eq!(fixture.files("Movies").len(), 2);
}

#[test]
fn a_look_and_a_cleanup_can_be_cancelled() {
    let (fixture, library) = scanned("Movies", &LEFT);
    let found = look(&fixture, library).found;
    let cancelled = Look::at(later());
    cancelled.cancel();
    assert!(wait(fixture.app.find_leftovers(vec![library], cancelled)).unwrap().is_none());

    let many: Vec<_> = found.iter().cycle().take(50_000).cloned().collect();
    let job = fixture.app.start_cleanup(many);
    fixture.app.cancel_job(job);
    assert_eq!(fixture.end_of(job), JobState::Cancelled);
    // Whole ones only.
    assert!([0, 2].contains(&fixture.files("Movies").len()));
}

#[test]
fn ten_thousand_leftovers_are_found_and_removed() {
    let fixture = fixture();
    for index in 0..10_000 {
        let folder = fixture.path(&format!("Movies/Film {index:05}"));
        fs::create_dir_all(&folder).unwrap();
        if index % 2 == 0 {
            fs::write(folder.join("movie.nfo"), "n").unwrap();
        }
    }
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    let start = std::time::Instant::now();
    let found = look(&fixture, library).found;
    assert_eq!(found.len(), 10_000);
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());

    let halfway = Look::at(later());
    let running = fixture.app.find_leftovers(vec![library], halfway.clone());
    std::thread::sleep(Duration::from_millis(300));
    let start = std::time::Instant::now();
    halfway.cancel();
    assert!(wait(running).unwrap().is_none(), "it was cancelled");
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
    assert_eq!(fixture.finish(fixture.app.start_cleanup(found)), []);
    assert!(start.elapsed() < Duration::from_mins(2), "{:?}", start.elapsed());
    assert_eq!(fs::read_dir(fixture.path("Movies")).unwrap().count(), 0);
}

/// Takes videos away as a user does, and scans.
fn lose(fixture: &Fixture, library: LibraryId, files: &[&str]) {
    for file in files {
        fs::remove_file(fixture.path(file)).unwrap();
    }
    fixture.scan(library);
}

#[test]
fn a_title_below_a_grouping_folder_is_found_and_goes() {
    let (fixture, library) = scanned(
        "Movies",
        &[
            "Drama/Heat (1995)/Heat (1995).mkv",
            "Drama/Heat (1995)/movie.nfo",
            "Drama/Jaws (1975)/Jaws (1975).mkv",
            "Drama/New/",
            "Comedy/Rio/Rio.mkv",
            "Comedy/Rio/movie.nfo",
            "Comedy/Duel/Duel.mkv",
            "Comedy/folder.jpg",
        ],
    );
    lose(&fixture, library, &["Movies/Drama/Heat (1995)/Heat (1995).mkv", "Movies/Comedy/Rio/Rio.mkv"]);
    let found = look(&fixture, library).found;
    assert_eq!(paths(&found), ["EmptyFolder Drama/New", "NoVideo Comedy/Rio", "NoVideo Drama/Heat (1995)"]);
    assert_eq!(fixture.finish(fixture.app.start_cleanup(found)), []);
    assert_eq!(
        fixture.files("Movies"),
        ["Comedy/Duel/Duel.mkv", "Comedy/folder.jpg", "Drama/Jaws (1975)/Jaws (1975).mkv"]
    );
}

/// Titles that are there, whose videos do not lie beside their other files.
const SPREAD: [&str; 27] = [
    "Heat (1995)/CD1/heat.cd1.mkv",
    "Heat (1995)/CD2/heat.cd2.mkv",
    "Heat (1995)/Artwork/poster.jpg",
    "Heat (1995)/Cover/folder.jpg",
    "Heat (1995)/Untertitel/heat.de.srt",
    "Disc film (2001)/Disc 1/BDMV/index.bdmv",
    "Disc film (2001)/Artwork/poster.jpg",
    "Up (2009)/1080p/Up.mkv",
    "Up (2009)/4K/movie.nfo",
    "Tron/1080p/Tron.mkv",
    "Tron/Director's Cut/movie.nfo",
    "Duel (1971).mkv",
    "Duel (1971)/movie.nfo",
    "Duel (1971)/poster.jpg",
    "Alien.1979.1080p.mkv",
    "Alien (1979)/movie.nfo",
    "Zulu CD1/zulu.mkv",
    "Zulu CD2/movie.nfo",
    "Jaws (1975)/The film itself/jaws.mkv",
    "Jaws (1975)/Jaws/movie.nfo",
    "Group/Rio (2011).mkv",
    "Group/Rio (2011)/movie.nfo",
    // Pictures alone do not say that they are of a film that is gone.
    "Alien Collection/poster.jpg",
    "Alien Collection/fanart.jpg",
    "Old covers/poster.jpg",
    "Texts/film.de.srt",
    "Texts/scene release.nfo",
];

#[test]
fn a_title_with_its_video_elsewhere_in_its_folder_keeps_everything() {
    finds("Movies", &SPREAD, &[]);
    let shows = [
        "Dark/Season 1/Dark - S01E01.mkv",
        "Dark/Artwork/poster.jpg",
        "Dark/metadata/tvshow.nfo",
        "Dark/Untertitel/Dark - S01E01.de.srt",
        "Dark/Book 2/Dark - S02E01.nfo",
    ];
    finds("Shows", &shows, &[]);
    // Without a scan as well.
    for (name, kind, files) in [("Movies", LibraryKind::Movies, &SPREAD[..]), ("Shows", LibraryKind::Tv, &shows)] {
        let plain = fixture();
        put(&plain, name, files);
        let library = plain.add_library(name, kind);
        assert_eq!(paths(&look(&plain, library).found), Vec::<String>::new());
    }
}

#[test]
fn a_drive_that_shows_everything_but_the_videos_has_no_leftovers() {
    let fixture = fixture();
    let video = |index: usize| format!("Movies/Film {index:02} (1990)/film.mkv");
    for index in 0..30 {
        fixture.write(&video(index), &"x".repeat(index + 100));
        fixture.write(&format!("Movies/Film {index:02} (1990)/movie.nfo"), &"n".repeat(index + 1));
    }
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    let lose = |range: std::ops::Range<usize>| {
        range.for_each(|index| fs::remove_file(fixture.path(&video(index))).unwrap());
        // At once, and also when a scan has believed it.
        let before = look(&fixture, library);
        fixture.scan(library);
        let after = look(&fixture, library);
        assert_eq!(before.incomplete, after.incomplete);
        after
    };
    let some = lose(0..15);
    assert_eq!((some.found.len(), some.incomplete.len()), (15, 0), "half of them is what a user can do");
    let picked = some.found;
    let most = lose(15..16);
    assert_eq!((most.found.len(), most.incomplete), (0, vec![fixture.path("Movies")]));
    // What was found before is still what it was.
    assert_eq!(fixture.finish(fixture.app.start_cleanup(picked[..1].to_vec())), []);

    // The advice on the page: the user takes the titles without a video out of the library.
    let rows = fixture.store().movie_rows(Some(library)).unwrap().into_iter();
    let gone = rows.filter(|row| row.gone).map(|row| ItemRef::Movie(row.id)).collect();
    wait(fixture.app.remove_items(gone)).unwrap();
    let left = look(&fixture, library);
    assert_eq!((left.found.len(), left.incomplete.len()), (15, 0));

    let (few, library) = scanned("Movies", &["Up/Up.mkv", "Up/movie.nfo", "Heat/Heat.mkv", "Heat/movie.nfo"]);
    fs::remove_file(few.path("Movies/Up/Up.mkv")).unwrap();
    few.scan(library);
    assert_eq!(paths(&look(&few, library).found), ["NoVideo Up"]);
    fs::remove_file(few.path("Movies/Heat/Heat.mkv")).unwrap();
    few.scan(library);
    let none = look(&few, library);
    assert_eq!((none.found.len(), none.incomplete), (0, vec![few.path("Movies")]));
}

#[test]
fn unwanted_files_are_those_of_titles_with_their_video() {
    let (fixture, library) = scanned(
        "Movies",
        &[
            "Heat (1995)/Heat (1995).mkv",
            "Heat (1995)/www.txt",
            "Heat (1995)/deep/site.txt",
            "Papers/tax.txt",
            "Papers/deep/diary.txt",
            "root.txt",
            "Packed.Film.2020/film.rar",
            "Packed.Film.2020/film.r00",
            "Shared/Jaws (1975).mkv",
            "Shared/Duel (1971).mkv",
            "Shared/mine.txt",
            "Up (2009)/Up (2009).mkv",
            "Up (2009)/www.txt",
        ],
    );
    unwanted(&fixture, &["*.txt", "*.rar", "*.r00"]);
    let mut expected =
        vec!["Unwanted Heat (1995)/deep/site.txt", "Unwanted Heat (1995)/www.txt", "Unwanted Up (2009)/www.txt"];
    assert_eq!(paths(&look(&fixture, library).found), expected);
    // Also when the library does not know yet that the video is gone.
    fs::remove_file(fixture.path("Movies/Up (2009)/Up (2009).mkv")).unwrap();
    expected.pop();
    let found = look(&fixture, library).found;
    assert_eq!(paths(&found), expected);
    assert_eq!(fixture.finish(fixture.app.start_cleanup(found)), []);
    assert_eq!(fixture.world.trash(), ["site.txt", "www.txt"]);
}

#[test]
fn a_large_flat_folder_is_quick_and_can_be_cancelled() {
    let fixture = fixture();
    fs::create_dir_all(fixture.path("Movies/All")).unwrap();
    for index in 0..10_000 {
        for end in ["mkv", "nfo", "jpg"] {
            fs::write(fixture.path(&format!("Movies/All/Film {index:05}.{end}")), "x").unwrap();
        }
        fs::write(fixture.path(&format!("Movies/All/Film {index:05}-sample.mkv")), "x").unwrap();
    }
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    let start = std::time::Instant::now();
    assert_eq!(look(&fixture, library).found.len(), 0);
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
}

#[cfg(unix)]
#[test]
fn what_was_deleted_before_an_error_is_told() {
    use std::os::unix::fs::PermissionsExt;
    let files = [
        "Up (2009)/Up (2009).mkv",
        "Up (2009)/movie.nfo",
        "Up (2009)/art/poster.jpg",
        "Up (2009)/extrafanart/fanart1.jpg",
        "Up (2009)/extrafanart/fanart2.jpg",
        "Heat/Heat.mkv",
    ];
    let (fixture, library) = scanned("Movies", &files);
    lose(&fixture, library, &["Movies/Up (2009)/Up (2009).mkv"]);
    fixture.world.lose_trash();
    fixture.change_all_settings(|settings| settings.delete_without_trash = true);
    let found = look(&fixture, library).found;
    assert_eq!(paths(&found), ["NoVideo Up (2009)"]);
    let set = |mode| {
        fs::set_permissions(fixture.path("Movies/Up (2009)/art"), fs::Permissions::from_mode(mode)).unwrap();
    };
    set(0o555);
    fixture.app.take_records();
    let errors = fixture.finish(fixture.app.start_cleanup(found));
    set(0o755);
    assert_eq!(errors, [("Up (2009)".to_owned(), ErrorCode::DeletedInPart)]);
    assert_eq!(fixture.files("Movies"), ["Heat/Heat.mkv", "Up (2009)/art/poster.jpg", "Up (2009)/movie.nfo"]);
    let deleted: Vec<_> = ended_files(&fixture).into_iter().map(|file| (file.path, file.kind)).collect();
    let file = |name: &str| (fixture.path(&format!("Movies/Up (2009)/{name}")), FileChangeKind::Deleted);
    assert_eq!(deleted, [file("extrafanart/fanart2.jpg"), file("extrafanart/fanart1.jpg"), file("extrafanart")]);
    let now = known(&fixture, library);
    fixture.scan(library);
    assert_eq!(known(&fixture, library), now, "a scan has nothing to add");
}

#[test]
fn packages_of_other_programs_keep_their_empty_folders() {
    finds(
        "Movies",
        &["Mine.fcpbundle/Settings.plist", "Mine.fcpbundle/Original Media/", "Mine.fcpbundle/Event/Render/", "New/"],
        &["EmptyFolder New"],
    );
}

/// What the library knows of the files, to compare it with what it knows after a scan.
fn known(fixture: &Fixture, library: LibraryId) -> Vec<(std::path::PathBuf, bool)> {
    let files = fixture.store().known_files(library).unwrap();
    let mut files: Vec<_> = files.into_iter().map(|file| (file.path, file.missing)).collect();
    files.sort();
    files
}

/// What the log says of the files that the jobs changed.
fn ended_files(fixture: &Fixture) -> Vec<mm_app::ChangedFile> {
    let records = fixture.app.take_records().into_iter();
    let jobs = records.filter_map(|record| match record.what {
        mm_app::Recorded::Job(job) => Some(job.files.list),
        mm_app::Recorded::File(_) => None,
    });
    jobs.flatten().collect()
}

/// A generator that gives the same numbers for the same seed.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 33).unwrap() % end
    }

    fn pick<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }
}

const FOLDERS: [&str; 13] = [
    "Heat (1995)",
    "Up (2009)",
    "Season 1",
    "Season 02",
    "Sample",
    "Subs",
    "Extras",
    "extrafanart",
    "CD1",
    "Old",
    ".actors",
    "@eaDir",
    "Drama",
];
/// Nobody may ever remove one of these.
const PRECIOUS: [&str; 19] = [
    "film.mkv",
    "Heat (1995).mkv",
    "Up (2009).CD1.avi",
    "Dark S01E02.ts",
    "sample film.mp4",
    "film.hevc",
    "film.iso",
    "film.strm",
    "song.mp3",
    "song.opus",
    "notes.docx",
    "film.mkv.part",
    ".mm-write-abcdef.tmp",
    ".secret",
    "noextension",
    "holiday.jpg",
    "Heat (1995).mkv.!qB",
    "book.epub",
    ".nomedia",
];
const COMMON: [&str; 12] = [
    "movie.nfo",
    "tvshow.nfo",
    "poster.jpg",
    "fanart.jpg",
    "Heat (1995)-poster.jpg",
    "Heat (1995).de.srt",
    "Up (2009).nfo",
    ".DS_Store",
    "Thumbs.db",
    "season01-poster.jpg",
    "www.url",
    "heat-sample.mkv",
];

/// All files, with the folders of films that are there: what belongs to those is as precious as the film.
fn precious(fixture: &Fixture) -> Vec<String> {
    let files = fixture.files("Lib");
    let is_precious = |file: &&String| {
        let name = file.rsplit('/').next().unwrap();
        // In these folders, images can have any name.
        let is_image_folder = [".actors/", "extrafanart/"].iter().any(|folder| file.contains(folder));
        PRECIOUS.contains(&name) && !(name == "holiday.jpg" && is_image_folder) || name.starts_with("new")
    };
    let precious: Vec<String> = files.iter().filter(is_precious).cloned().collect();
    let videos = precious.iter().filter(|file| [".mkv", ".avi", ".ts", ".mp4"].iter().any(|end| file.ends_with(end)));
    let homes: Vec<String> = videos
        .filter_map(|film| Some(film.rsplit_once('/')?.0.to_owned()))
        .filter(|home| !home.contains("@eaDir") && !home.contains(".actors"))
        .collect();
    let is_junk = |file: &str| file.ends_with("www.url") || file.to_lowercase().contains("sample");
    let is_of_film = |file: &&String| {
        !is_junk(file)
            && !file.ends_with(".DS_Store")
            && !file.ends_with("Thumbs.db")
            && homes.iter().any(|home| file.starts_with(&format!("{home}/")))
    };
    let mut all: Vec<String> = files.iter().filter(is_of_film).cloned().chain(precious.clone()).collect();
    all.sort();
    all.dedup();
    all
}

#[test]
fn nothing_precious_ever_goes() {
    let mut removed = 0;
    for seed in 1..=120_u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let fixture = fixture();
        let mut size = 0;
        let mut add = |random: &mut Random, count: usize, most_precious: usize| {
            for _ in 0..count {
                let depth = random.below(4);
                let mut path = "Lib".to_owned();
                for _ in 0..depth {
                    path = format!("{path}/{}", random.pick(&FOLDERS));
                }
                size += 1;
                match random.below(10) {
                    0 => fs::create_dir_all(fixture.path(&path)).unwrap(),
                    kind if kind <= most_precious => {
                        // Films are larger, so that samples have one.
                        let content = "x".repeat(10_000 + size);
                        fixture.write(&format!("{path}/{}", random.pick(&PRECIOUS)), &content);
                    }
                    _ => fixture.write(&format!("{path}/{}", random.pick(&COMMON)), &"x".repeat(size)),
                }
            }
        };
        let kind = [LibraryKind::Movies, LibraryKind::Tv, LibraryKind::Mixed][random.below(3)];
        add(&mut random, 40, 2);
        let library = fixture.add_library("Lib", kind);
        unwanted(&fixture, [&["*.url"][..], &["*"], &["*.mkv", "*.jpg", "*.nfo"]][random.below(3)]);
        if random.below(4) > 0 {
            fixture.scan(library);
        }
        // Films that somebody deletes, and a scan that knows about it, or not.
        for file in fixture.files("Lib") {
            if random.below(3) == 0 && file.contains(".mkv") {
                fs::remove_file(fixture.path(&format!("Lib/{file}"))).unwrap();
            }
        }
        let mut is_scanned = random.below(2) == 0;
        if is_scanned {
            fixture.scan(library);
        }
        // Another run adds files to what was found.
        let found = look(&fixture, library).found;
        for index in 0..random.below(3) {
            if let Some(leftover) = found.get(random.below(found.len().max(1))) {
                let folder = fixture.path("Lib").join(&leftover.path);
                if folder.is_dir() {
                    fs::write(folder.join(format!("new{index}.mkv")), "new").unwrap();
                    is_scanned = false;
                }
            }
        }
        if random.below(2) == 0 {
            fixture.world.lose_trash();
            fixture.change_all_settings(|settings| settings.delete_without_trash = true);
        }
        let (before, all) = (precious(&fixture), fixture.files("Lib").len());
        fixture.finish(fixture.app.start_cleanup(found.clone()));
        if is_scanned {
            agrees_with_a_scan(&fixture, library, seed);
        }
        let after = fixture.files("Lib");
        let lost: Vec<_> = before.iter().filter(|file| !after.contains(file)).collect();
        // With `*` on the list of the user, files of unknown type are what he wants to lose.
        let lost: Vec<_> = lost
            .into_iter()
            .filter(|file| {
                !found
                    .iter()
                    .any(|leftover| leftover.kind == LeftoverKind::Unwanted && leftover.path == Path::new(file))
                    || !["notes.docx", "noextension", "book.epub"].iter().any(|own| file.ends_with(own))
            })
            .collect();
        assert!(lost.is_empty(), "seed {seed}: {lost:?} of {:?}", paths(&found));
        removed += all - after.len();
    }
    assert!(removed > 100, "the test removes too little to say something: {removed}");
}

/// The app knows without a scan what it removed.
fn agrees_with_a_scan(fixture: &Fixture, library: LibraryId, seed: u64) {
    let now = known(fixture, library);
    fixture.scan(library);
    assert_eq!(known(fixture, library), now, "seed {seed}: a scan knows it better");
}

/// The ways in which titles lie in their folders. `@` is the title.
const SHAPES: [&[&str]; 13] = [
    &["@/@.mkv", "@/movie.nfo", "@/poster.jpg", "@/art/fanart.jpg"],
    &["@/CD1/@ CD1.avi", "@/CD1/movie.nfo", "@/CD2/@ CD2.avi", "@/CD2/movie.nfo", "@/movie.nfo"],
    &["@ CD1/@ CD1.avi", "@ CD1/movie.nfo", "@ CD2/@ CD2.avi", "@ CD2/movie.nfo"],
    &["@/VIDEO_TS/VIDEO_TS.IFO", "@/VIDEO_TS/VTS_01_1.VOB", "@/movie.nfo", "@/extrafanart/fanart1.jpg"],
    &["@/Disc 1/BDMV/index.bdmv", "@/Disc 1/movie.nfo", "@/Disc 2/BDMV/index.bdmv", "@/Disc 2/movie.nfo"],
    &["@/1080p/@.mkv", "@/1080p/movie.nfo", "@/4K/@.mkv", "@/4K/movie.nfo", "@/4K/poster.jpg"],
    &["@/@ - 1080p.mkv", "@/@ - 4K.mkv", "@/@.nfo", "@/Subs/@.de.srt"],
    &["@/Director's Cut/@.mkv", "@/Director's Cut/movie.nfo", "@/Theatrical/@.mkv", "@/Theatrical/movie.nfo"],
    &["@/film/@.mkv", "@/about/movie.nfo", "@/about/poster.jpg", "@/@.jpg"],
    &["@/film/@.mkv", "@/bonus/movie.nfo", "@/bonus/@ - part two.mkv", "@/movie.nfo"],
    &["@.mkv", "@/movie.nfo", "@/poster.jpg"],
    &["@.mkv", "@.nfo", "@-poster.jpg"],
    &[
        "@/tvshow.nfo",
        "@/Season 1/@ S01E01.mkv",
        "@/Season 1/@ S01E01.nfo",
        "@/Season 2/@ S02E01.mkv",
        "@/Season 2/x.nfo",
    ],
];
/// Folders that hold titles, but are none. The last one could be one.
const GROUPS: [&str; 6] = ["", "Drama/", "A-Z/", "Movies/Old ones/", "1990s/", "Best of 2019/"];

#[test]
fn titles_stay_as_long_as_one_of_their_videos_is_there() {
    let is_video = |file: &str| [".mkv", ".avi", ".VOB", ".IFO", ".bdmv"].iter().any(|end| file.ends_with(end));
    let (mut gone, mut kept) = (0, 0);
    for seed in 1..=60_u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let fixture = fixture();
        let mut titles: Vec<(usize, String, Vec<String>)> = Vec::new();
        for index in 0..12 {
            let (group, shape) = (random.pick(&GROUPS), random.below(SHAPES.len()));
            let title =
                format!("{} {}", ["Heat", "Up", "Zulu", "Alien"][index % 4], ["Lake", "Road", "Hill"][index / 4]);
            let title = if random.below(3) == 0 { title } else { format!("{title} ({})", 1970 + index) };
            let files = SHAPES[shape].iter().map(|file| format!("{group}{}", file.replace('@', &title)));
            titles.push((shape, format!("{group}{title}"), files.collect()));
        }
        let all: Vec<String> = titles.iter().flat_map(|title| title.2.clone()).collect();
        put(&fixture, "Lib", &all.iter().map(String::as_str).collect::<Vec<_>>());
        if random.below(2) == 0 {
            fixture.write("Lib/Drama/folder.jpg", "an image of the user");
        }
        let kind = [LibraryKind::Movies, LibraryKind::Mixed][random.below(2)];
        let library = fixture.add_library("Lib", kind);
        let (is_known, is_scanned) = (random.below(4) > 0, random.below(2) == 0);
        if is_known {
            fixture.scan(library);
        }
        for file in all.iter().filter(|file| is_video(file)) {
            if random.below(2) == 0 {
                fs::remove_file(fixture.path(&format!("Lib/{file}"))).unwrap();
            }
        }
        if is_scanned {
            fixture.scan(library);
        }
        let before = fixture.files("Lib");
        let found = look(&fixture, library);
        let errors = fixture.finish(fixture.app.start_cleanup(found.found.clone()));
        assert_eq!(errors, [], "seed {seed}: the second look sees the same");
        let after = fixture.files("Lib");
        for (shape, title, files) in &titles {
            let of_title = |all: &[String]| files.iter().filter(|file| all.contains(file)).cloned().collect::<Vec<_>>();
            let (old, new) = (of_title(&before), of_title(&after));
            if old.iter().any(|file| is_video(file)) {
                assert_eq!(new, old, "seed {seed}: {title} has a video");
                kept += 1;
            } else if new.is_empty() {
                gone += 1;
            } else {
                // Whole folders directly in the library have nothing that speaks for them.
                let is_plain = [0, 1, 6].contains(shape) && !title.contains('/');
                let is_sure = is_plain && is_known && is_scanned && found.incomplete.is_empty();
                assert!(!is_sure, "seed {seed}: {title} is gone, but {new:?} stays");
            }
        }
        if is_scanned {
            agrees_with_a_scan(&fixture, library, seed);
        }
    }
    assert!(gone > 20 && kept > 200, "too little to say something: {gone} gone, {kept} kept");
}
