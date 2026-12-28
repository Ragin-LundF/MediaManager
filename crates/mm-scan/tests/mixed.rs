//! Movies and series in one library: which folder is what.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::path::{Path, PathBuf};

use common::{Library, all_files, movies, remember};
use mm_domain::files::{KnownFile, KnownFolder};
use mm_domain::ids::{EpisodeId, ItemRef, MovieId, RootId, ShowId};
use mm_domain::library::LibraryKind;
use mm_scan::{RootScan, ScannedFile, show_folder_of};

const MOVIES: &[&str] = &[
    "movie/Comedy/Clerks [1994 1080p].mkv",
    "movie/Comedy/Mallrats [1995 1080p].mkv",
    "movie/Comedy/Mallrats [1995 1080p].nfo",
    "movie/A/Apollo 13 (1995)/Apollo 13.mkv",
    "movie/A/Apollo 13 (1995)/poster.jpg",
    "movie/A/Apollo 13 (1995)/Extras/Making of S01E01.mkv",
    "movie/O/Ocean's 11.mkv",
    "movie/O/Ocean's 12.mkv",
    "movie/1917 (2019)/1917.mkv",
    "movie/Fargo (1996)/Fargo.mkv",
    "movie/Dune/Dune Part 1.mkv",
    "movie/Dune/Dune Part 2.mkv",
    "movie/Long One/CD1/a.mkv",
    "movie/Long One/CD2/b.mkv",
    "movie/Disc (2001)/VIDEO_TS/VIDEO_TS.IFO",
    "movie/Star Wars/Star Wars Episode 4.mkv",
    "movie/Star Wars/Star Wars Episode 5.mkv",
    "movie/Series 7 (2001)/Series 7.mkv",
    "movie/Specials/Concert (2003).mkv",
    "movie/S1m0ne (2002)/S1m0ne.mkv",
    "loose.mkv",
];

const SHOWS: &[&str] = &[
    "TV show/Serien/Star Trek - Voyager/Staffel 06 [1080p]/Star Trek - Voyager - S06E17 - Das Geistervolk.mkv",
    "TV show/Serien/Star Trek - Voyager/poster.jpg",
    "TV show/Serien/Dutton Ranch/Staffel 01 [2160p]/Dutton Ranch - S01E06 [2160p].mkv",
    "TV show/Serien/Fargo (2014)/Season 1/01 - The Crocodile's Dilemma.mkv",
    "TV show/Serien/Chernobyl (2019)/Chernobyl 1x01.mkv",
    "TV show/Serien/Chernobyl (2019)/Chernobyl 1x02.mkv",
    "TV show/Serien/Chernobyl (2019)/bonus.mkv",
    "TV show/Serien/Dark/Dark S01/Dark.S01E01.mkv",
    "TV show/Serien/Dark/Dark S02/Dark.S02E01.mkv",
    "TV show/Serien/Dark/Specials/Dark.S00E01.mkv",
    "TV show/Serien/Lost/Lost.S01E02.1080p.WEB/abc.mkv",
    "TV show/Serien/Monk/Season 1 (2002)/S01E01 split/S01E01.cd1.mkv",
    "TV show/Serien/Monk/Season 1 (2002)/S01E01 split/S01E01.cd2.mkv",
    "TV show/Serien/Taboo/tvshow.nfo",
    "TV show/Serien/Taboo/Part 1.mkv",
    "TV show/Serien/Discs/Season 1/Disc 1/VIDEO_TS/VIDEO_TS.IFO",
    "TV show/Serien/V/Staffel 1 [1080p]/V.S01E01.mkv",
    "TV show/Star Trek/Star Trek Picard/Star Trek Picard S01E01.mkv",
    "TV show/Star Trek/Star Trek Discovery/Star Trek Discovery S01E01.mkv",
];

fn mixed(files: &[&str]) -> Library {
    Library::new(LibraryKind::Mixed, files)
}

fn shows(scan: &RootScan) -> Vec<&str> {
    scan.shows.iter().map(|show| show.folder.to_str().unwrap()).collect()
}

#[test]
fn every_folder_goes_to_its_kind() {
    let scan = mixed(&[MOVIES, SHOWS, &["Dark S01E03.mkv", "Dark S01E03.srt"]].concat()).scan(&[]);
    let names = ["Chernobyl (2019)", "Dark", "Discs", "Dutton Ranch", "Fargo (2014)", "Lost", "Monk"];
    let mut expected: Vec<String> = names.map(|name| format!("TV show/Serien/{name}")).into();
    expected.extend(["Star Trek - Voyager", "Taboo", "V"].map(|name| format!("TV show/Serien/{name}")));
    expected.extend(["Discovery", "Picard"].map(|name| format!("TV show/Star Trek/Star Trek {name}")));
    assert_eq!(shows(&scan), expected);
    assert_eq!(unassigned(&scan), ["Dark S01E03.mkv"]);
    // Nothing is lost between the two, and nothing is in both.
    let mut files: Vec<_> = all_files(&scan).iter().map(|file| file.path.clone()).collect();
    files.sort();
    let mut expected: Vec<PathBuf> = [MOVIES, SHOWS].concat().iter().map(PathBuf::from).collect();
    let of_discs = |path: &PathBuf| path.file_name().is_some_and(|name| name == "VIDEO_TS.IFO");
    for path in expected.iter_mut().filter(|path| of_discs(path)) {
        path.pop();
    }
    expected.sort();
    assert_eq!(files, expected);
}

#[test]
fn movies_are_grouped_as_in_a_library_of_movies() {
    let scan = mixed(&[MOVIES, SHOWS].concat()).scan(&[]);
    let alone = Library::new(LibraryKind::Movies, MOVIES).scan(&[]);
    assert_eq!(movies(&scan), movies(&alone));
    let groups = |scan: &RootScan| -> Vec<_> {
        scan.movies.iter().map(|movie| (movie.folder.clone(), movie.layout, movie.files.len())).collect()
    };
    assert_eq!(groups(&scan), groups(&alone));
}

#[test]
fn shows_are_grouped_as_in_a_library_of_shows() {
    let files = [
        "Dark/Season 1/Dark.S01E01.mkv",
        "Dark/poster.jpg",
        "Outer/tvshow.nfo",
        "Outer/S01E01.mkv",
        "Outer/Inner/tvshow.nfo",
    ];
    let (mixed, alone) = (mixed(&files), Library::new(LibraryKind::Tv, &files));
    let groups = |scan: RootScan| -> Vec<_> {
        let shows = scan.shows.into_iter();
        shows.map(|show| (show.folder, show.parsed, show.files.len(), show.episodes.len())).collect()
    };
    assert_eq!(groups(mixed.scan(&[])), groups(alone.scan(&[])));
}

/// What the app knows after a scan.
fn store(scan: &RootScan) -> (Vec<KnownFile>, Vec<KnownFolder>) {
    let mut known = remember(scan);
    let mut own = |item: ItemRef, files: &[ScannedFile]| {
        for file in known.iter_mut().filter(|file| files.iter().any(|own| own.path == file.path)) {
            file.owners = vec![item];
        }
    };
    for (id, movie) in (1..).zip(&scan.movies) {
        own(ItemRef::Movie(MovieId(id)), &movie.files);
    }
    let mut folders = Vec::new();
    for (id, show) in (1..).zip(&scan.shows) {
        own(ItemRef::Show(ShowId(id)), &show.files);
        for episode in &show.episodes {
            own(ItemRef::Episode(EpisodeId(id)), &episode.files);
        }
        folders.push(known_folder(show.folder.to_str().unwrap(), true));
    }
    (known, folders)
}

fn known_folder(folder: &str, is_show: bool) -> KnownFolder {
    KnownFolder { root_id: RootId(1), folder: folder.into(), is_show }
}

/// Unassigned videos are in no item, so each scan finds them again.
fn assert_nothing_new(library: &Library, scan: &RootScan) {
    let (known, folders) = store(scan);
    let again = library.scan_with(&known, &folders);
    let unassigned = scan.unassigned.clone();
    assert_eq!(again, RootScan { unassigned, ..RootScan::default() });
}

fn film_folders(scan: &RootScan) -> Vec<&str> {
    scan.movies.iter().map(|movie| movie.folder.to_str().unwrap()).collect()
}

fn unassigned(scan: &RootScan) -> Vec<&str> {
    scan.unassigned.iter().map(|video| video.path.to_str().unwrap()).collect()
}

/// Files of a folder with its shows, the folders of its movies and its unassigned videos.
type Case<'a> = (&'a [&'a str], &'a [&'a str], &'a [&'a str], &'a [&'a str]);

const CASES: &[Case] = &[
    // Loose episodes in a folder of titles.
    (&["Filme/Dark S01E01.mkv", "Filme/Heat (1995)/Heat.mkv"], &[], &["Filme/Heat (1995)"], &["Filme/Dark S01E01.mkv"]),
    (
        &["TV/Serien/Lost S01E01.mkv", "TV/Serien/Dark/Season 1/1.mkv", "TV/Serien/Monk/tvshow.nfo"],
        &["TV/Serien/Dark", "TV/Serien/Monk"],
        &[],
        &["TV/Serien/Lost S01E01.mkv"],
    ),
    // A season nobody can place does not swallow the shows beside it.
    (&["Serien/Staffel 1/01.mkv", "Serien/Dark/Staffel 1/01.mkv"], &["Serien/Dark", "Serien/Staffel 1"], &[], &[]),
    (&["Dark/Season 1/01.mkv", "Dark/More/Interview.mkv"], &["Dark"], &[], &[]),
    // Films with names like seasons and episodes.
    (&["movie/4x4 (2019).mkv"], &[], &["movie"], &[]),
    (&["movie/10x10 (2018)/10x10.mkv", "4x4 (2019).mkv"], &[], &["", "movie/10x10 (2018)"], &[]),
    (&["movie/Series 7/Series 7.mkv"], &[], &["movie/Series 7"], &[]),
    (&["Luther/Series 1/01.mkv", "Luther/Series 2/01.mkv"], &["Luther"], &[], &[]),
    (&["Luther/Series 1/Luther S01E01.mkv"], &["Luther"], &[], &[]),
    // Series with names like something else.
    (&["Serien/Extras/Extras S01E01.mkv"], &["Serien/Extras"], &[], &[]),
    (
        &["Serien/Extras/Extras S01E01.mkv", "Serien/Lost S01E01.mkv"],
        &["Serien/Extras"],
        &[],
        &["Serien/Lost S01E01.mkv"],
    ),
    // Season folders whose files only have a number.
    (&["Dark/1. Staffel/01 - x.mkv"], &["Dark"], &[], &[]),
    (&["Dark/Staffel 01 (2017)/01 - x.mkv"], &["Dark"], &[], &[]),
    (&["Dark/Season 01 1080p/01 - x.mkv"], &["Dark"], &[], &[]),
    (&["Dark/Staffel 1 - Komplett/01 - x.mkv"], &["Dark"], &[], &[]),
    (&["Dark/Dark Staffel 1/01 - x.mkv"], &["Dark"], &[], &[]),
    (&["Serien/Dark Staffel 1/01 - x.mkv"], &["Serien/Dark Staffel 1"], &[], &[]),
    // Discs and folders of episodes.
    (&["Dark/Dark S01 D1/VIDEO_TS/VIDEO_TS.IFO", "Dark/Dark S01 D2/VIDEO_TS/VIDEO_TS.IFO"], &["Dark"], &[], &[]),
    (&["Chernobyl/1x01/a.mkv", "Chernobyl/1x02/b.mkv"], &["Chernobyl"], &[], &[]),
    (
        &["Serien/Dark.S01E01.WEB/a.mkv", "Serien/Lost.S01E01.WEB/b.mkv"],
        &["Serien/Dark.S01E01.WEB", "Serien/Lost.S01E01.WEB"],
        &[],
        &[],
    ),
];

#[test]
fn hard_cases_go_to_their_kind_and_stay_there() {
    for (files, expected_shows, films, loose) in CASES {
        let library = mixed(files);
        let scan = library.scan(&[]);
        assert_eq!(shows(&scan), *expected_shows, "{files:?}");
        assert_eq!(film_folders(&scan), *films, "{files:?}");
        assert_eq!(unassigned(&scan), *loose, "{files:?}");
        assert_nothing_new(&library, &scan);
    }
}

#[test]
fn a_second_scan_finds_nothing() {
    let library = mixed(&[MOVIES, SHOWS].concat());
    assert_nothing_new(&library, &library.scan(&[]));
}

/// Scans as a library of `kind`, then as a mixed one with the `new` files.
fn turned(kind: LibraryKind, files: &[&str], new: &[&str]) -> RootScan {
    let mut library = Library::new(kind, files);
    let (known, folders) = store(&library.scan(&[]));
    library.kind = LibraryKind::Mixed;
    for file in new {
        library.write(file, "");
    }
    library.scan_with(&known, &folders)
}

#[test]
fn a_library_that_becomes_mixed_keeps_its_titles() {
    let files = [MOVIES, SHOWS, &["Dark S01E03.mkv"]].concat();
    assert_eq!(turned(LibraryKind::Movies, &files, &[]), RootScan::default());
    let shows = ["Band of Brothers/Part 1.mkv", "TV/Drama/Dark/Season 1/1.mkv", "TV/Heat (1995)/Heat.mkv"];
    assert_eq!(turned(LibraryKind::Tv, &shows, &[]), RootScan::default());
}

#[test]
fn known_movies_only_stop_their_own_folder() {
    // Loose in a folder of titles, beside a known one.
    let watched = &["Videos/Dark/Dark S01E01.mkv", "Videos/Dark/Dark S01E02.mkv"];
    let scan = turned(LibraryKind::Movies, watched, &["Videos/Fargo S01E01.mkv"]);
    assert_eq!((shows(&scan), scan.movies.len(), unassigned(&scan)), (vec![], 0, vec!["Videos/Fargo S01E01.mkv"]));
    let new = ["Videos/Dark/tvshow.nfo", "Videos/Dark/1.mkv", "Videos/Lost/Lost S01E01.mkv"];
    let scan = turned(LibraryKind::Movies, &["Videos/Heat (1995).mkv"], &new);
    assert_eq!((shows(&scan), scan.movies.len()), (vec!["Videos/Dark", "Videos/Lost"], 1));
    // The next season is no show of its own, whatever lies beside it.
    let new = ["Dark/tvshow.nfo", "Dark/Season 2/S02E01/a.mkv"];
    let scan = turned(LibraryKind::Movies, &["Dark/Season 1/Dark S01E01.mkv"], &new);
    assert_eq!((shows(&scan), scan.missing.len()), (vec![], 0));
}

#[test]
fn a_known_show_keeps_its_folder_without_any_sign() {
    let scan = turned(LibraryKind::Tv, &["Band of Brothers/Part 1.mkv"], &["Band of Brothers/Part 2.mkv"]);
    assert_eq!((shows(&scan), scan.movies.len()), (vec!["Band of Brothers"], 0));
    assert_eq!(scan.shows[0].episodes.len(), 2);
}

#[test]
fn what_was_away_for_a_scan_comes_back_as_it_was() {
    for (kind, file) in
        [(LibraryKind::Tv, "Band of Brothers/Part 1.mkv"), (LibraryKind::Movies, "Dark/Season 1/Dark S01E01.mkv")]
    {
        let mut library = Library::new(kind, &[file]);
        let (mut known, folders) = store(&library.scan(&[]));
        library.kind = LibraryKind::Mixed;
        for file in &mut known {
            file.missing = true;
        }
        let scan = library.scan_with(&known, &folders);
        assert_eq!((scan.shows.len(), scan.movies.len()), if kind == LibraryKind::Tv { (1, 0) } else { (0, 1) });
    }
}

#[test]
fn a_title_that_was_renamed_outside_the_app_keeps_its_kind() {
    let rename = |kind, files: &[&str], moves: &[(&str, &str)]| {
        let mut library = Library::new(kind, &[]);
        for file in files {
            library.write(file, file);
        }
        let (known, folders) = store(&library.scan(&[]));
        library.kind = LibraryKind::Mixed;
        for (from, to) in moves {
            std::fs::create_dir_all(library.path(to).parent().unwrap()).unwrap();
            std::fs::rename(library.path(from), library.path(to)).unwrap();
        }
        library.scan_with(&known, &folders)
    };
    let band = &["Band/Part 1.mkv", "Band/Bonus/Interview.mkv", "Band/Part Two.mkv"];
    let scan = rename(LibraryKind::Tv, band, &[("Band", "Serien/Band (2001)")]);
    assert_eq!((shows(&scan), scan.movies.len()), (vec!["Serien/Band (2001)"], 0));
    let scan = rename(LibraryKind::Tv, &["Band/Staffel 1/1.mkv"], &[("Band/Staffel 1/1.mkv", "Bund/Season 1/01.mkv")]);
    assert_eq!((shows(&scan), scan.movies.len()), (vec!["Bund"], 0));
    let scan = rename(LibraryKind::Movies, &["Dark/Dark S01E01.mkv"], &[("Dark", "Dark (2017)")]);
    assert_eq!((shows(&scan), film_folders(&scan)), (vec![], vec!["Dark (2017)"]));
    // Among films, an episode is no reason to take them for a show, and it does not become one of them.
    let library = Library::new(LibraryKind::Mixed, &["Filme/Heat (1995).mkv", "Filme/Up (2009).mkv", "Band/1.mkv"]);
    library.write("Band/Part 1.mkv", "one");
    let (mut known, mut folders) = store(&library.scan(&[]));
    for file in known.iter_mut().filter(|file| file.path.starts_with("Band")) {
        file.owners = vec![ItemRef::Episode(EpisodeId(1))];
    }
    folders.push(known_folder("Band", true));
    std::fs::rename(library.path("Band/Part 1.mkv"), library.path("Filme/Part 1.mkv")).unwrap();
    let scan = library.scan_with(&known, &folders);
    assert_eq!((scan.shows.len(), scan.movies.len(), unassigned(&scan)), (1, 2, vec!["Filme/Part 1.mkv"]));
}

/// A movie that was moved into the folder of a show, and a show in that of another one.
#[test]
fn a_known_title_in_the_folder_of_a_show_stays_one_of_its_own() {
    let library = mixed(&["Dark/Season 1/Dark S01E01.mkv", "Heat (1995)/poster.jpg", "Band/Part 1.mkv"]);
    library.write("Heat (1995)/Heat.mkv", "heat");
    let (mut known, mut folders) = store(&library.scan(&[]));
    let band = known.iter_mut().find(|file| file.path.starts_with("Band")).unwrap();
    (band.owners, band.path) = (vec![ItemRef::Episode(EpisodeId(9))], "Dark/Band/Part 1.mkv".into());
    folders.push(known_folder("Dark/Band", true));
    for folder in ["Heat (1995)", "Band"] {
        std::fs::rename(library.path(folder), library.path("Dark").join(folder)).unwrap();
    }
    library.write("Dark/Season 1/Dark S01E02.mkv", "");
    let scan = library.scan_with(&known, &folders);
    assert_eq!(film_folders(&scan), ["Dark/Heat (1995)"]);
    let episodes: Vec<_> = scan.shows.iter().map(|show| (show.folder.to_str().unwrap(), show.episodes.len())).collect();
    assert_eq!(episodes, [("Dark", 2)]);
}

#[test]
fn the_user_has_the_last_word_about_a_folder() {
    let library = mixed(&[
        "Dark/tvshow.nfo",
        "Dark/Season 1/Dark S01E01.mkv",
        "Dark/Dark 1x02.mkv",
        "Band/Part 1.mkv",
        "Band/Part 2.mkv",
    ]);
    let answers = [known_folder("Dark", false), known_folder("Band", true)];
    let scan = library.scan_with(&[], &answers);
    assert_eq!((shows(&scan), film_folders(&scan)), (vec!["Band"], vec!["Dark", "Dark/Season 1"]));
    let (known, mut folders) = store(&scan);
    folders.extend(answers);
    assert_eq!(shows(&library.scan_with(&known, &folders)), [] as [&str; 0]);
}

#[test]
fn the_folder_of_a_show_is_above_its_seasons_and_episodes() {
    for (folder, has_episodes, expected) in [
        ("TV/Dark/Season 1", false, "TV/Dark"),
        ("TV/Dark/Dark S01 1080p/S01E02 split", false, "TV/Dark"),
        ("TV/Dark/1x02", false, "TV/Dark"),
        ("TV/Dark/Specials", false, "TV/Dark"),
        ("movie/Series 7", false, "movie/Series 7"),
        ("Luther/Series 1", true, "Luther"),
        ("Season 1", true, "Season 1"),
        ("", true, ""),
    ] {
        assert_eq!(show_folder_of(folder.as_ref(), has_episodes), Path::new(expected), "{folder}");
    }
}
