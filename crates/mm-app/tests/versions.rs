//! Versions the user sorts by hand, and movies that are there twice.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::fs;
use std::path::Path;

use common::{Fixture, library, movies_in, wait};
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, LibraryId, Timestamp};
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_domain::metadata::UserState;
use mm_domain::movies::{Movie, MovieLayout};

/// Per movie its folder and files; videos with their version and part.
fn content(fixture: &Fixture, library: LibraryId) -> Vec<String> {
    let describe = |movie: Movie| {
        let file = |file: &MediaFile| {
            let version = file.version.as_ref().map_or_default(|version| format!(" [{version}]"));
            let part = file.part.map_or_default(|part| format!(" #{part}"));
            let missing = if file.missing { " missing" } else { "" };
            format!("{}{version}{part}{missing}", file.path.display())
        };
        let mut files: Vec<_> = movie.files.iter().map(file).collect();
        files.sort();
        let layout = if movie.layout == MovieLayout::SharedFolder { " (shared)" } else { "" };
        format!("{} @ {}{layout}: {}", movie.metadata.title, movie.folder.display(), files.join(", "))
    };
    let rows = fixture.movies(library);
    let mut movies: Vec<_> =
        rows.into_iter().map(|row| describe(wait(fixture.app.movie(row.id)).unwrap().unwrap())).collect();
    movies.sort();
    movies
}

fn video(movie: &Movie, name: &str) -> mm_domain::ids::MediaFileId {
    let is_it = |file: &&MediaFile| file.role == FileRole::Video && file.path.ends_with(name);
    movie.files.iter().find(is_it).unwrap().id
}

fn rename(fixture: &Fixture, library: LibraryId, title: &str) -> Vec<(String, ErrorCode)> {
    let items = vec![ItemRef::Movie(fixture.movie(library, title).id)];
    let plan = wait(fixture.app.preview_rename(library, items)).unwrap();
    assert!(plan.items.iter().all(|item| item.conflicts.is_empty()), "{plan:?}");
    fixture.finish(fixture.app.start_rename(library, plan))
}

fn split(fixture: &Fixture, library: LibraryId, title: &str, name: &str) {
    let movie = fixture.movie(library, title);
    assert_eq!(fixture.finish(fixture.app.start_split(library, movie.id, video(&movie, name))), []);
}

fn merge(fixture: &Fixture, library: LibraryId, into: &str, other: &str) -> Vec<(String, ErrorCode)> {
    let (into, other) = (fixture.movie(library, into), fixture.movie(library, other));
    fixture.finish(fixture.app.start_merge(library, into.id, vec![other.id]))
}

/// Touches the folder, so that the next scan groups its files again.
fn rescan(fixture: &Fixture, library: LibraryId, touched: &[&str]) {
    for folder in touched {
        fixture.write(&format!("Movies/{folder}/notes.nfo"), "nothing");
    }
    assert_eq!(fixture.scan(library).1, []);
    for folder in touched {
        fs::remove_file(fixture.path(&format!("Movies/{folder}/notes.nfo"))).unwrap();
    }
    assert_eq!(fixture.scan(library).1, []);
    for movie in fixture.movies(library) {
        let mut movie = wait(fixture.app.movie(movie.id)).unwrap().unwrap();
        movie.files.retain(|file| !(file.missing && file.path.ends_with("notes.nfo")));
        fixture.store().save_movies(&[movie]).unwrap();
    }
}

const TWO_VERSIONS: &[(&str, &str)] = &[
    ("Heat (1995)/Heat (1995) - 1080p.mkv", "a"),
    ("Heat (1995)/Heat (1995) - 4K.mkv", "bb"),
    ("Heat (1995)/Heat (1995) - 4K.de.srt", "text"),
    ("Heat (1995)/poster.jpg", "image"),
];

#[test]
fn a_version_becomes_a_movie_of_its_own_and_a_scan_does_not_bring_it_back() {
    let (fixture, library) = movies_in(TWO_VERSIONS);
    let before = content(&fixture, library);
    let files = fixture.files("Movies");
    split(&fixture, library, "Heat", "Heat (1995) - 4K.mkv");
    let after = [
        "Heat @ Heat (1995) (shared): Heat (1995)/Heat (1995) - 1080p.mkv, Heat (1995)/poster.jpg",
        "Heat @ Heat (1995) (shared): Heat (1995)/Heat (1995) - 4K.de.srt, Heat (1995)/Heat (1995) - 4K.mkv",
    ];
    assert_eq!(content(&fixture, library), after);
    assert_eq!(fixture.files("Movies"), files);

    rescan(&fixture, library, &["Heat (1995)"]);
    assert_eq!(content(&fixture, library), after);

    // Replaced by another file, it still is the same movie.
    fs::remove_file(fixture.path("Movies/Heat (1995)/Heat (1995) - 4K.mkv")).unwrap();
    fixture.write("Movies/Heat (1995)/Heat (1995) - 2160p.mkv", "cccc");
    fixture.scan(library);
    let replaced = content(&fixture, library);
    assert_eq!(replaced.len(), 2, "{replaced:?}");
    assert!(replaced.iter().any(|movie| movie.contains("2160p.mkv") && !movie.contains("1080p")), "{replaced:?}");
    fs::remove_file(fixture.path("Movies/Heat (1995)/Heat (1995) - 2160p.mkv")).unwrap();
    fixture.write("Movies/Heat (1995)/Heat (1995) - 4K.mkv", "bb");
    fixture.scan(library);

    // Merged again, all is as it was.
    let movies = fixture.movies(library);
    let with_poster = movies.iter().find(|movie| movie.poster.is_some()).unwrap().id;
    let others = movies.iter().map(|movie| movie.id).filter(|id| *id != with_poster).collect();
    assert_eq!(fixture.finish(fixture.app.start_merge(library, with_poster, others)), []);
    assert_eq!(content(&fixture, library), before);
    rescan(&fixture, library, &["Heat (1995)"]);
    assert_eq!(content(&fixture, library), before);
}

#[test]
fn movies_of_two_folders_become_one_that_scans_and_a_rename_keep_together() {
    let (fixture, library) = movies_in(&[
        ("Blade Runner (1982)/Blade Runner (1982).mkv", "a"),
        ("Blade Runner (1982)/movie.nfo", "<movie><title>Blade Runner</title><year>1982</year></movie>"),
        ("Blade Runner (1982)/poster.jpg", "first"),
        ("Director/Blade Runner Directors Cut.mkv", "bb"),
        ("Director/Blade Runner Directors Cut.de.srt", "text"),
        ("Director/movie.nfo", "<movie><title>Director</title></movie>"),
        ("Director/poster.jpg", "second"),
    ]);
    let mut kept = fixture.movie(library, "Blade Runner");
    kept.metadata.plot = Some("Mine".to_owned());
    fixture.store().save_movies(std::slice::from_ref(&kept)).unwrap();
    assert_eq!(merge(&fixture, library, "Blade Runner", "Director"), []);
    let merged = content(&fixture, library);
    assert_eq!(merged.len(), 1, "{merged:?}");
    assert!(merged[0].starts_with("Blade Runner @ Blade Runner (1982): "), "{merged:?}");
    assert!(merged[0].contains("Directors Cut.mkv [Director's Cut]"), "{merged:?}");

    for touched in [&["Director"][..], &["Blade Runner (1982)"], &["Blade Runner (1982)", "Director"]] {
        rescan(&fixture, library, touched);
        assert_eq!(content(&fixture, library), merged, "{touched:?}");
    }
    let movie = fixture.movie(library, "Blade Runner");
    assert_eq!((movie.id, movie.metadata.plot.as_deref()), (kept.id, Some("Mine")));
    let poster = fixture.movies(library)[0].poster.unwrap();
    let path = wait(fixture.app.file_path(poster.file_id)).unwrap().unwrap();
    assert!(path.ends_with("Blade Runner (1982)/poster.jpg"), "{path:?}");

    let home = "Movies/Blade Runner (1982)";
    let before = fixture.files("Movies");
    assert_eq!(rename(&fixture, library, "Blade Runner"), []);
    let files = fixture.files("Movies");
    let videos: Vec<_> = files.iter().filter(|file| file.contains(".mkv")).collect();
    assert!(videos.len() == 2 && videos.iter().all(|file| file.starts_with("Blade Runner (1982)/")), "{files:?}");
    // The second poster has no place there; nothing is overwritten or lost.
    assert_eq!(fixture.read("Movies/Blade Runner (1982)/poster.jpg"), "first");
    assert_eq!(fixture.read("Movies/Director/poster.jpg"), "second");
    // Nor does its NFO file come along, which knows another title.
    assert_eq!(
        fixture.read(&format!("{home}/movie.nfo")),
        "<movie><title>Blade Runner</title><year>1982</year></movie>"
    );
    for _ in 0..2 {
        let items = vec![ItemRef::Movie(movie.id)];
        assert_eq!(wait(fixture.app.preview_rename(library, items)).unwrap().items, [], "all is done");
        fixture.scan(library);
        assert_eq!(fixture.titles(library), ["Blade Runner"]);
    }

    let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
    assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);
    assert_eq!(fixture.files("Movies"), before);
    assert_eq!(fixture.movie(library, "Blade Runner").folder, Path::new("Blade Runner (1982)"));
}

const TWO_FOLDERS: &[(&str, &str)] = &[
    ("z.heat/heat.mkv", "a"),
    ("z.heat/movie.nfo", "<movie><title>Heat</title><year>1995</year></movie>"),
    ("Another/x.mkv", "bb"),
    ("Another/movie.nfo", "<movie><title>Another</title></movie>"),
];

#[test]
fn the_folder_of_the_kept_movie_survives_a_rename_and_its_undo() {
    let (fixture, library) = movies_in(TWO_FOLDERS);
    assert_eq!(merge(&fixture, library, "Heat", "Another"), []);
    assert_eq!(rename(&fixture, library, "Heat"), []);
    assert_eq!(fixture.movie(library, "Heat").folder, Path::new("Heat (1995)"));
    let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
    assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);
    assert_eq!(fixture.movie(library, "Heat").folder, Path::new("z.heat"));
}

#[test]
fn a_movie_can_move_into_the_folder_of_its_other_version() {
    let (fixture, library) = movies_in(&[
        ("heat.1995.x264/heat.mkv", "a"),
        ("heat.1995.x264/movie.nfo", "<movie><title>Heat</title><year>1995</year></movie>"),
        ("heat.1995.x264/poster.jpg", "kept"),
        ("Heat (1995)/x.mkv", "bb"),
        ("Heat (1995)/movie.nfo", "<movie><title>Another</title></movie>"),
        ("Heat (1995)/poster.jpg", "merged"),
        ("Heat (1995)/Subs/English.srt", "text"),
    ]);
    assert_eq!(merge(&fixture, library, "Heat", "Another"), []);
    let before = fixture.files("Movies");
    assert_eq!(rename(&fixture, library, "Heat"), []);
    assert_eq!(fixture.movie(library, "Heat").folder, Path::new("Heat (1995)"));
    assert_eq!(
        [fixture.read("Movies/Heat (1995)/poster.jpg"), fixture.read("Movies/heat.1995.x264/poster.jpg")],
        ["kept", "merged"]
    );
    fixture.scan(library);
    assert_eq!(fixture.titles(library), ["Heat"]);
    let items = vec![ItemRef::Movie(fixture.movie(library, "Heat").id)];
    assert_eq!(wait(fixture.app.preview_rename(library, items)).unwrap().items, []);

    let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
    assert_eq!(fixture.finish(fixture.app.undo_rename(run)), []);
    assert_eq!(fixture.files("Movies"), before);
}

#[test]
fn only_nfo_files_beside_the_kept_movie_count() {
    let (fixture, library) = movies_in(TWO_FOLDERS);
    assert_eq!(merge(&fixture, library, "Heat", "Another"), []);
    for file in ["movie.nfo", "x.nfo"] {
        let nfo = "<movie><title>Changed</title><playcount>3</playcount><watched>true</watched></movie>";
        fixture.write(&format!("Movies/Another/{file}"), nfo);
        fixture.scan(library);
        assert_eq!(fixture.titles(library), ["Heat"], "{file}");
    }
    fixture.write("Movies/z.heat/movie.nfo", "<movie><title>Heat!</title><year>1995</year></movie>");
    fixture.scan(library);
    assert_eq!(fixture.titles(library), ["Heat!"]);
}

#[test]
fn names_of_versions_differ_and_survive_a_scan() {
    let (fixture, library) = movies_in(TWO_VERSIONS);
    let movie = fixture.movie(library, "Heat");
    let name_all = |names: &[(&str, &str)]| {
        let names = names.iter().map(|(file, name)| (video(&movie, file), (*name).to_owned())).collect();
        assert_eq!(fixture.finish(fixture.app.start_name_versions(library, movie.id, names)), []);
    };
    let name = |file: &str, name: &str| name_all(&[(file, name)]);
    name("Heat (1995) - 4K.mkv", " Remastered ");
    name("Heat (1995) - 1080p.mkv", "remastered");
    rescan(&fixture, library, &["Heat (1995)"]);
    let found = content(&fixture, library);
    assert!(found[0].contains("4K.mkv [Remastered]") && found[0].contains("1080p.mkv [remastered 2]"), "{found:?}");
    name_all(&[("Heat (1995) - 4K.mkv", "remastered 2"), ("Heat (1995) - 1080p.mkv", "Remastered")]);
    let swapped = content(&fixture, library);
    assert!(
        swapped[0].contains("4K.mkv [remastered 2]") && swapped[0].contains("1080p.mkv [Remastered]"),
        "{swapped:?}"
    );
    name("Heat (1995) - 4K.mkv", "");
    assert!(content(&fixture, library)[0].contains("4K.mkv [4K]"));
}

#[test]
fn parts_stay_together() {
    let (fixture, library) = movies_in(&[
        ("Das Boot/Das Boot CD1.avi", "a"),
        ("Das Boot/Das Boot CD2.avi", "bb"),
        ("Das Boot/Das Boot.srt", "text"),
        ("Boot 1080p/Das Boot 1080p.mkv", "ccc"),
        ("Boot 1080p/movie.nfo", "<movie><title>Other</title></movie>"),
    ]);
    // The parts are neither versions nor copies.
    let found = wait(fixture.app.duplicates()).unwrap();
    assert!(found.movies.is_empty() && found.versions.is_empty(), "{found:?}");
    let boot = fixture.movie(library, "Das Boot");
    let job = fixture.app.start_split(library, boot.id, video(&boot, "Das Boot CD2.avi"));
    assert_eq!(fixture.finish(job), [("Das Boot".to_owned(), ErrorCode::NotFound)]);

    assert_eq!(merge(&fixture, library, "Other", "Das Boot"), []);
    let merged = content(&fixture, library);
    assert!(merged.len() == 1 && merged[0].contains("CD1.avi [Version 1] #1"), "{merged:?}");
    assert!(merged[0].contains("CD2.avi [Version 1] #2"), "{merged:?}");
    let versions = wait(fixture.app.duplicates()).unwrap().versions;
    assert!(versions.len() == 1 && versions[0].videos.len() == 3, "{versions:?}");
    rescan(&fixture, library, &["Das Boot", "Boot 1080p"]);
    assert_eq!(content(&fixture, library), merged);

    split(&fixture, library, "Other", "Das Boot CD2.avi");
    let after = [
        "Das Boot @ Das Boot: Das Boot/Das Boot CD1.avi #1, Das Boot/Das Boot CD2.avi #2, Das Boot/Das Boot.srt",
        "Other @ Boot 1080p: Boot 1080p/Das Boot 1080p.mkv, Boot 1080p/movie.nfo",
    ];
    assert_eq!(content(&fixture, library), after);
    rescan(&fixture, library, &["Das Boot", "Boot 1080p"]);
    assert_eq!(content(&fixture, library), after);
}

#[test]
fn copies_are_found_across_libraries_but_only_merged_within_a_folder() {
    let tmdb =
        |title: &str, id: u32| format!("<movie><title>{title}</title><uniqueid type=\"tmdb\">{id}</uniqueid></movie>");
    let (fixture, library_id) = movies_in(&[
        ("Heat (1995)/heat.mkv", "a"),
        ("Heat (1995)/heat.nfo", &tmdb("Heat", 949)),
        ("Dune (1984)/dune.mkv", "bb"),
        ("Dune (2021)/dune.mkv", "ccc"),
        ("Alien (1979)/alien.mkv", "dddd"),
    ]);
    fixture.write("Other/Hitze/hitze.mkv", "eeeee");
    fixture.write("Other/Hitze/hitze.nfo", &tmdb("Hitze", 949));
    fixture.write("Other/Alien 1979 German/alien.mkv", "ffffff");
    let mut both = wait(fixture.app.libraries()).unwrap().remove(0);
    both.roots.extend(library("", LibraryKind::Movies, &[&fixture.path("More")]).roots);
    fixture.write("More/Heat (1995)/heat.mkv", "gggggggg");
    fixture.write("More/Heat (1995)/heat.nfo", &tmdb("Heat 2", 949));
    wait(fixture.app.save_library(both)).unwrap();
    fixture.scan(library_id);
    let other = fixture.add_library("Other", LibraryKind::Movies);
    fixture.scan(other);

    let copies = wait(fixture.app.duplicates()).unwrap().movies;
    let titles: Vec<Vec<_>> =
        copies.iter().map(|group| group.iter().map(|movie| movie.metadata.title.as_str()).collect()).collect();
    assert_eq!(titles, [vec!["Alien", "Alien"], vec!["Heat", "Heat 2", "Hitze"]]);
    let refused = [("Heat".to_owned(), ErrorCode::OtherFolder)];
    assert_eq!(merge(&fixture, library_id, "Heat", "Heat 2"), refused);

    // A copy that is gone is none.
    fs::remove_dir_all(fixture.path("Other/Alien 1979 German")).unwrap();
    fixture.scan(other);
    assert_eq!(wait(fixture.app.duplicates()).unwrap().movies.len(), 1);
}

#[test]
fn only_different_ids_of_one_provider_tell_movies_apart() {
    let nfo = |title: &str, provider: &str, id: &str| {
        format!("<movie><title>{title}</title><year>1995</year><uniqueid type=\"{provider}\">{id}</uniqueid></movie>")
    };
    let (fixture, _) = movies_in(&[
        ("a/a.mkv", "a"),
        ("a/a.nfo", &nfo("Heat", "tmdb", "949")),
        ("b/b.mkv", "bb"),
        ("b/b.nfo", &nfo("Heat", "imdb", "tt0113277")),
        ("c/c.mkv", "ccc"),
        ("c/c.nfo", &nfo("Twins", "tmdb", "1")),
        ("d/d.mkv", "dddd"),
        ("d/d.nfo", &nfo("Twins", "tmdb", "2")),
        // Could be either of them.
        ("e/e.mkv", "eeeee"),
        ("e/e.nfo", &nfo("Twins", "imdb", "tt0000003")),
    ]);
    let copies = wait(fixture.app.duplicates()).unwrap().movies;
    let titles: Vec<Vec<_>> =
        copies.iter().map(|group| group.iter().map(|movie| movie.metadata.title.as_str()).collect()).collect();
    assert_eq!(titles, [vec!["Heat", "Heat"]]);
}

#[test]
fn what_the_user_did_with_a_movie_is_not_lost() {
    let (fixture, library) = movies_in(&[
        ("Heat/Heat.1995.mkv", "a"),
        ("Second/x.mkv", "bb"),
        ("Second/x.nfo", "<movie><title>Second</title></movie>"),
        ("Third/Third.1995.Open.Matte.mkv", "ccc"),
    ]);
    let mut second = fixture.movie(library, "Second");
    second.user = UserState {
        watched: true,
        play_count: 2,
        last_played: Some(Timestamp(7)),
        rating: Some(8.),
        note: Some("Good".to_owned()),
    };
    fixture.store().save_movies(std::slice::from_ref(&second)).unwrap();
    assert_eq!(merge(&fixture, library, "Heat", "Second"), []);
    assert_eq!(merge(&fixture, library, "Heat", "Third"), []);
    let merged = fixture.movie(library, "Heat");
    assert_eq!(merged.user, second.user);
    let names: Vec<_> = merged.files.iter().filter_map(|file| file.version.as_deref()).collect();
    assert_eq!(names, ["Version 1", "Version 2", "Open Matte"]);

    split(&fixture, library, "Heat", "x.mkv");
    let seen = UserState { rating: None, note: None, ..second.user };
    assert_eq!(fixture.movie(library, "Second").user, seen);
}

#[test]
fn a_gone_version_is_not_replaced_by_a_file_of_another_folder() {
    let (fixture, library) = movies_in(TWO_FOLDERS);
    assert_eq!(merge(&fixture, library, "Heat", "Another"), []);
    fs::remove_file(fixture.path("Movies/Another/x.mkv")).unwrap();
    fixture.write("Movies/z.heat/heat - Extended.mkv", "ccccc");
    fixture.scan(library);
    let found = content(&fixture, library);
    assert!(found.len() == 1 && found[0].contains("Another/x.mkv") && found[0].contains("missing"), "{found:?}");
}
