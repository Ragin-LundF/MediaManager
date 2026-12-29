//! Scan, rename, scan again: the same titles come back, and a second rename has nothing to do.

#![allow(clippy::unwrap_used, clippy::assert_is_empty, reason = "helper functions of tests")]

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use common::{Disk, conflicts, episode, existing, movie, season, show};
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{MediaFileId, RootId};
use mm_domain::library::{LibraryKind, LibraryRoot};
use mm_domain::movies::Movie;
use mm_domain::profile::RenameTemplates;
use mm_domain::rename::{ConflictReason, RenamePlan};
use mm_domain::tv::{Episode, EpisodeNumber, Season, Show};
use mm_naming::names::{MoviePlace, movie_nfo, video_bases};
use mm_naming::plan::{ExistingFiles, MovieToRename, ShowToRename, plan_movies, plan_shows};
use mm_scan::{MovieGroup, RootScan, ScanRequest, ScannedFile, ShowGroup, scan_root};

fn scan(kind: LibraryKind, files: &[String]) -> RootScan {
    let temp = tempfile::tempdir().unwrap();
    for file in files {
        let path = temp.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }
    let root = LibraryRoot { id: RootId(1), path: temp.path().to_owned() };
    let request =
        ScanRequest { kind, root: &root, known: &[], folders: &[], bad_words: &[], skipped_folders: &[], only: None };
    scan_root(&request, &AtomicBool::new(false), &|_| {}).unwrap()
}

fn media_file(file: &ScannedFile) -> MediaFile {
    MediaFile {
        id: MediaFileId::NEW,
        root_id: RootId(1),
        path: file.path.clone(),
        role: file.role.clone(),
        size: file.size,
        modified: file.modified,
        part: file.part,
        version: file.version.clone(),
        missing: false,
        info: None,
    }
}

fn movie_of(id: usize, group: &MovieGroup) -> Movie {
    let mut movie = movie(i64::try_from(id).unwrap(), &group.parsed.title, 0, "", &[]);
    movie.folder.clone_from(&group.folder);
    movie.layout = group.layout;
    movie.metadata.year = group.parsed.year;
    movie.edition.clone_from(&group.parsed.edition);
    movie.files = group.files.iter().map(media_file).collect();
    movie
}

fn show_of(group: &ShowGroup) -> (Show, Vec<Season>, Vec<Episode>) {
    let mut show = show(&group.parsed.title, 0, group.folder.to_str().unwrap(), &[]);
    show.metadata.year = group.parsed.year;
    show.files = group.files.iter().map(media_file).collect();
    let seasons = group.seasons.iter().map(|group| {
        let mut season = season(&show, group.season, &[]);
        season.files = group.files.iter().map(media_file).collect();
        season
    });
    let seasons = seasons.collect();
    let episodes = group.episodes.iter().flat_map(|group| {
        let show = &show;
        let numbers = group.parsed.episodes.iter().map(|number| (group.parsed.season.unwrap(), *number));
        numbers.map(move |(season, number)| {
            let mut episode = episode(show, season, number, "Title", &[]);
            episode.files = group.files.iter().map(media_file).collect();
            episode
        })
    });
    let episodes = episodes.collect();
    (show, seasons, episodes)
}

fn plan(kind: LibraryKind, files: &[String], templates: &RenameTemplates) -> RenamePlan {
    let scan = scan(kind, files);
    match kind {
        LibraryKind::Movies => {
            let movies: Vec<Movie> = scan.movies.iter().enumerate().map(|(id, group)| movie_of(id, group)).collect();
            let movies: Vec<_> =
                movies.iter().map(|movie| MovieToRename { movie, set: None, stays_beside_others: false }).collect();
            plan_movies(&movies, templates, ExistingFiles::default()).unwrap()
        }
        LibraryKind::Tv | LibraryKind::Mixed | LibraryKind::Music => {
            let shows: Vec<_> = scan.shows.iter().map(show_of).collect();
            let shows: Vec<_> =
                shows.iter().map(|(show, seasons, episodes)| ShowToRename { show, seasons, episodes }).collect();
            plan_shows(&shows, templates, ExistingFiles::default()).unwrap()
        }
    }
}

/// What the user sees in the library: titles and numbers, each with its parts and versions, and the roles of all files.
fn titles(kind: LibraryKind, files: &[String]) -> Vec<String> {
    let scan = scan(kind, files);
    let details = |files: &[ScannedFile]| {
        let videos = files.iter().filter(|file| file.role == FileRole::Video);
        let mut videos: Vec<_> = videos.map(|file| (file.part, file.version.clone())).collect();
        videos.sort();
        let roles: BTreeSet<String> = files.iter().map(|file| format!("{:?}", file.role)).collect();
        format!("{videos:?} {roles:?} {}", files.len())
    };
    let movies = scan
        .movies
        .iter()
        .map(|movie| format!("{} {:?} {}", movie.parsed.title, movie.parsed.year, details(&movie.files)));
    let episodes = scan.shows.iter().flat_map(|show| &show.episodes).map(|episode| {
        format!("S{:?}E{:?} {}", episode.parsed.season, episode.parsed.episodes, details(&episode.files))
    });
    let mut titles: Vec<String> = movies.chain(episodes).collect();
    titles.extend(scan.unassigned.iter().map(|file| format!("unassigned {}", file.path.display())));
    titles.sort();
    titles
}

fn assert_round_trip(kind: LibraryKind, templates: &RenameTemplates, files: &[&str], expected: &[&str]) {
    let before: Vec<String> = files.iter().map(|&file| file.to_owned()).collect();
    let rename = plan(kind, &before, templates);
    assert_eq!(conflicts(&rename), [], "{files:?}");
    let mut disk = Disk::with(files.iter().map(PathBuf::from));
    disk.run_plan(&rename);
    let after = disk.files();
    assert_eq!(after, expected);
    assert_eq!(titles(kind, &after), titles(kind, &before));
    assert_eq!(plan(kind, &after, templates).items, [], "a second rename has nothing to do");
}

fn assert_movies(files: &[&str], expected: &[&str]) {
    assert_round_trip(LibraryKind::Movies, &RenameTemplates::default(), files, expected);
}

fn assert_shows(files: &[&str], expected: &[&str]) {
    assert_round_trip(LibraryKind::Tv, &RenameTemplates::default(), files, expected);
}

#[test]
fn parts_in_sibling_folders() {
    assert_movies(
        &[
            "Old/Braveheart (1995) DVD1/x.avi",
            "Old/Braveheart (1995) DVD1/x.srt",
            "Old/Braveheart (1995) DVD1/x.nfo",
            "Old/Braveheart (1995) DVD1/poster.jpg",
            "Old/Braveheart (1995) DVD2/x.avi",
            "Old/Braveheart (1995) DVD2/x.srt",
            "Old/Braveheart (1995) DVD2/poster.jpg",
        ],
        &[
            "Old/Braveheart (1995)/Braveheart (1995) cd1.avi",
            "Old/Braveheart (1995)/Braveheart (1995) cd1.srt",
            "Old/Braveheart (1995)/Braveheart (1995) cd2.avi",
            "Old/Braveheart (1995)/Braveheart (1995) cd2.srt",
            "Old/Braveheart (1995)/Braveheart (1995).nfo",
            "Old/Braveheart (1995)/CD2/poster.jpg",
            "Old/Braveheart (1995)/poster.jpg",
        ],
    );
}

#[test]
fn parts_in_sibling_folders_that_keep_their_file_names() {
    let templates = RenameTemplates { movie_file: String::new(), ..RenameTemplates::default() };
    assert_round_trip(
        LibraryKind::Movies,
        &templates,
        &["Heat (1995) CD1/x.avi", "Heat (1995) CD1/movie.nfo", "Heat (1995) CD2/x.avi", "Heat (1995) CD2/x.srt"],
        &["Heat (1995)/CD1/x.avi", "Heat (1995)/CD2/x.avi", "Heat (1995)/CD2/x.srt", "Heat (1995)/movie.nfo"],
    );
}

#[test]
fn discs_in_sibling_folders() {
    assert_movies(
        &[
            "Heat (1995) CD1/VIDEO_TS/VIDEO_TS.IFO",
            "Heat (1995) CD1/VIDEO_TS/VIDEO_TS.nfo",
            "Heat (1995) CD1/VIDEO_TS/VTS_01_1.VOB",
            "Heat (1995) CD1/movie.nfo",
            "Heat (1995) CD2/VIDEO_TS/VIDEO_TS.IFO",
            "Heat (1995) CD2/VIDEO_TS/VTS_01_1.VOB",
            "Heat (1995) CD2/notes.txt",
        ],
        &[
            "Heat (1995)/CD1/VIDEO_TS/VIDEO_TS.IFO",
            "Heat (1995)/CD1/VIDEO_TS/VIDEO_TS.nfo",
            "Heat (1995)/CD1/VIDEO_TS/VTS_01_1.VOB",
            "Heat (1995)/CD2/VIDEO_TS/VIDEO_TS.IFO",
            "Heat (1995)/CD2/VIDEO_TS/VTS_01_1.VOB",
            "Heat (1995)/movie.nfo",
            "Heat (1995)/notes.txt",
        ],
    );
}

#[test]
fn a_loose_dvd_moves_with_its_folder() {
    let files = ["Heat 1995/poster.jpg", "Heat 1995/VIDEO_TS.IFO", "Heat 1995/VTS_01_1.VOB", "Heat 1995/VTS_01_2.VOB"];
    let expected = files.map(|file| file.replace("Heat 1995", "Heat (1995)"));
    assert_movies(&files, &expected.each_ref().map(String::as_str));

    assert_movies(
        &["Heat 1995 CD1/VIDEO_TS.IFO", "Heat 1995 CD1/VTS_01_1.VOB", "Heat 1995 CD2/VIDEO_TS.IFO"],
        &["Heat (1995)/CD1/VIDEO_TS.IFO", "Heat (1995)/CD1/VTS_01_1.VOB", "Heat (1995)/CD2/VIDEO_TS.IFO"],
    );
}

#[test]
fn a_loose_blu_ray_moves_with_its_folder() {
    assert_movies(
        &["Ran 1985/index.bdmv", "Ran 1985/STREAM/00001.m2ts"],
        &["Ran (1985)/index.bdmv", "Ran (1985)/STREAM/00001.m2ts"],
    );
}

#[test]
fn a_loose_disc_among_other_movies_is_a_conflict() {
    for files in [&["VIDEO_TS.IFO", "VTS_01_1.VOB"][..], &["index.bdmv", "STREAM/00001.m2ts"]] {
        let files: Vec<String> = files.iter().map(|&file| file.to_owned()).collect();
        let plan = plan(LibraryKind::Movies, &files, &RenameTemplates::default());
        assert!(!plan.items.is_empty());
        for item in &plan.items {
            assert_eq!(
                item.conflicts.iter().map(|conflict| conflict.reason).collect::<Vec<_>>(),
                [ConflictReason::CannotMove]
            );
        }
    }
}

#[test]
fn a_file_outside_the_folders_of_its_movie_stays_and_is_listed() {
    let mut heat = movie(1, "Heat", 1995, "heat", &["heat.mkv"]);
    heat.files.push(common::file("elsewhere", "heat.srt", LibraryKind::Movies));
    let plan = plan_movies(
        &[MovieToRename { movie: &heat, set: None, stays_beside_others: false }],
        &RenameTemplates::default(),
        existing(&[]),
    )
    .unwrap();
    assert_eq!(conflicts(&plan), []);
    assert_eq!(plan.items[0].stays, [std::path::Path::new("elsewhere/heat.srt")]);
}

#[test]
fn an_edition_is_only_in_the_name_of_its_file() {
    assert_movies(
        &["Heat (1995)/Heat (1995).mkv", "Heat (1995)/Heat (1995) {edition-Extended}.mkv"],
        &["Heat (1995)/Heat (1995) - Extended Edition.mkv", "Heat (1995)/Heat (1995).mkv"],
    );
    let plex = RenameTemplates {
        movie_file: "${title} (${year}) {edition-${edition}}".to_owned(),
        movie_folder: "${title}".to_owned(),
        ..RenameTemplates::default()
    };
    let files = ["Heat (1995).mkv".to_owned(), "Heat (1995) {edition-Extended}.mkv".to_owned()];
    let files = files.map(|file| format!("Heat (1995)/{file}"));
    let mut disk = Disk::with(files.iter().map(PathBuf::from));
    disk.run_plan(&plan(LibraryKind::Movies, &files, &plex));
    let names: Vec<String> = disk.files();
    assert!(names.iter().all(|name| name.matches("Extended").count() <= 1), "{names:?}");
    assert_eq!(names.iter().filter(|name| name.contains("Extended")).count(), 1, "{names:?}");
}

#[test]
fn versions_that_differ_in_edition_and_resolution() {
    assert_movies(
        &[
            "Heat (1995)/Heat (1995) Extended 1080p.mkv",
            "Heat (1995)/Heat (1995) Theatrical 1080p.mkv",
            "Heat (1995)/Heat (1995) Theatrical 1080p.de.srt",
        ],
        &[
            "Heat (1995)/Heat (1995) - Extended Edition.mkv",
            "Heat (1995)/Heat (1995) - Theatrical Edition.de.srt",
            "Heat (1995)/Heat (1995) - Theatrical Edition.mkv",
        ],
    );
}

#[test]
fn grouping_folders_stay() {
    assert_movies(
        &[
            "Kids/Bluey.2018/bluey.mkv",
            "Kids & Co./What?/Up (2009).mkv",
            "SciFi/Alien (1979).mkv",
            "SciFi/Aliens (1986).mkv",
        ],
        &[
            "Kids & Co./Up (2009)/Up (2009).mkv",
            "Kids/Bluey (2018)/Bluey (2018).mkv",
            "SciFi/Alien (1979)/Alien (1979).mkv",
            "SciFi/Aliens (1986)/Aliens (1986).mkv",
        ],
    );
    assert_shows(
        &["Kids/Bluey 2018/tvshow.nfo", "Kids/Bluey 2018/S01E01.mkv", "Dark 2017/S01E01.mkv"],
        &[
            "Dark (2017)/Season 01/Dark - S01E01 - Title.mkv",
            "Kids/Bluey (2018)/Season 01/Bluey - S01E01 - Title.mkv",
            "Kids/Bluey (2018)/tvshow.nfo",
        ],
    );
}

#[test]
fn episodes_on_discs() {
    assert_shows(
        &[
            "Dark (2017)/Dark S01E01/Dark S01E01-thumb.jpg",
            "Dark (2017)/Dark S01E01/Dark S01E01.nfo",
            "Dark (2017)/Dark S01E01/Extras/interview.mkv",
            "Dark (2017)/Dark S01E01/VIDEO_TS/VIDEO_TS.IFO",
            "Dark (2017)/Dark S01E01/VIDEO_TS/VTS_01_1.VOB",
            "Dark (2017)/Staffel 1/Dark.S01E02E03/BDMV/index.bdmv",
            "Dark (2017)/Staffel 1/Dark.S01E02E03/BDMV/STREAM/00001.m2ts",
            "Dark (2017)/Staffel 1/S01E04 loose/VIDEO_TS.IFO",
            "Dark (2017)/Staffel 1/S01E04 loose/VTS_01_1.VOB",
            "Dark (2017)/Staffel 1/S01E05 CD1/VIDEO_TS/VIDEO_TS.IFO",
            "Dark (2017)/Staffel 1/S01E05 CD2/VIDEO_TS/VIDEO_TS.IFO",
        ],
        &[
            "Dark (2017)/Season 01/Dark - S01E01 - Title/Dark - S01E01 - Title-thumb.jpg",
            "Dark (2017)/Season 01/Dark - S01E01 - Title/Dark - S01E01 - Title.nfo",
            "Dark (2017)/Season 01/Dark - S01E01 - Title/Extras/interview.mkv",
            "Dark (2017)/Season 01/Dark - S01E01 - Title/VIDEO_TS/VIDEO_TS.IFO",
            "Dark (2017)/Season 01/Dark - S01E01 - Title/VIDEO_TS/VTS_01_1.VOB",
            "Dark (2017)/Season 01/Dark - S01E02-E03 - Title/BDMV/index.bdmv",
            "Dark (2017)/Season 01/Dark - S01E02-E03 - Title/BDMV/STREAM/00001.m2ts",
            "Dark (2017)/Season 01/Dark - S01E04 - Title/VIDEO_TS.IFO",
            "Dark (2017)/Season 01/Dark - S01E04 - Title/VTS_01_1.VOB",
            "Dark (2017)/Season 01/Dark - S01E05 - Title cd1/VIDEO_TS/VIDEO_TS.IFO",
            "Dark (2017)/Season 01/Dark - S01E05 - Title cd2/VIDEO_TS/VIDEO_TS.IFO",
        ],
    );
}

#[test]
fn episodes_on_discs_that_keep_their_names() {
    let templates = RenameTemplates { episode_file: String::new(), ..RenameTemplates::default() };
    assert_round_trip(
        LibraryKind::Tv,
        &templates,
        &["Dark (2017)/S01E05 CD1/VIDEO_TS/VIDEO_TS.IFO", "Dark (2017)/S01E05 CD2/VIDEO_TS/VIDEO_TS.IFO"],
        &[
            "Dark (2017)/Season 01/S01E05 CD1/VIDEO_TS/VIDEO_TS.IFO",
            "Dark (2017)/Season 01/S01E05 CD2/VIDEO_TS/VIDEO_TS.IFO",
        ],
    );
}

/// The user gave the number; nothing on disk has it.
#[test]
fn a_disc_directly_in_a_season_folder() {
    let show = show("Dark", 2017, "Dark (2017)", &[]);
    let rename = |files: &[&str]| {
        let mut pilot = episode(&show, 1, 1, "Title", files);
        pilot.files[0].role = FileRole::Video;
        plan_shows(
            &[ShowToRename { show: &show, seasons: &[], episodes: &[pilot] }],
            &RenameTemplates::default(),
            existing(&[]),
        )
        .unwrap()
    };
    let plan = rename(&["Season 01/VIDEO_TS"]);
    let mut disk = Disk::with(["Dark (2017)/Season 01/VIDEO_TS/VIDEO_TS.IFO".into()]);
    disk.run_plan(&plan);
    assert_eq!(disk.files(), ["Dark (2017)/Season 01/Dark - S01E01 - Title/VIDEO_TS/VIDEO_TS.IFO"]);
    let loose = rename(&["Season 01/VIDEO_TS.IFO"]);
    assert_eq!(conflicts(&loose), [("Dark (2017)/Season 01/VIDEO_TS.IFO".to_owned(), ConflictReason::CannotMove)]);
}

#[test]
fn samples_and_trailers_of_release_folders_stay_what_they_are() {
    assert_shows(
        &[
            "Dark (2017)/Dark.S01E01-GRP/grp.mkv",
            "Dark (2017)/Dark.S01E01-GRP/Sample/s.mkv",
            "Dark (2017)/Dark.S01E01-GRP/Trailers/t.mkv",
        ],
        &[
            "Dark (2017)/Season 01/Dark - S01E01 - Title.mkv",
            "Dark (2017)/Season 01/Dark - S01E01 - Title.s-sample.mkv",
            "Dark (2017)/Season 01/Dark - S01E01 - Title.t-trailer.mkv",
        ],
    );
}

#[test]
fn files_beside_a_disc_are_named_after_its_folder() {
    let of_show = scan(LibraryKind::Tv, &["Dark/Mr. Dark S01E01/BDMV/index.bdmv".to_owned()]);
    let files: Vec<MediaFile> = of_show.shows[0].episodes[0].files.iter().map(media_file).collect();
    assert_eq!(video_bases(&files), ["Mr. Dark S01E01"]);

    let of_movie = scan(LibraryKind::Movies, &["Heat (1995)/VIDEO_TS.IFO".to_owned()]);
    let place = MoviePlace::of(&movie_of(1, &of_movie.movies[0]));
    assert_eq!(movie_nfo(&mm_domain::profile::Profile::default(), &place), ["movie.nfo"]);
}

/// Numbers in the DVD order need not be those on the disk.
#[test]
fn discs_that_swap_numbers() {
    let mut show = show("Dark", 2017, "Dark (2017)", &[]);
    show.order = mm_domain::tv::EpisodeOrder::Dvd;
    let episodes = [(1, 2), (2, 1)].map(|(aired, dvd)| {
        let folder = format!("Season 01/Dark - S01E{aired:02} - Title/VIDEO_TS");
        let mut episode = episode(&show, 1, aired, "Title", &[&folder]);
        episode.files[0].role = FileRole::Video;
        episode.numbers.dvd = Some(EpisodeNumber { season: 1, episode: dvd });
        episode
    });
    let show = ShowToRename { show: &show, seasons: &[], episodes: &episodes };
    let plan = plan_shows(&[show], &RenameTemplates::default(), existing(&[])).unwrap();
    assert_eq!(conflicts(&plan), []);
    let paths = [1, 2].map(|number| format!("Dark (2017)/Season 01/Dark - S01E{number:02} - Title/VIDEO_TS/a.VOB"));
    let mut disk = Disk::with(paths.iter().map(PathBuf::from));
    disk.run_plan(&plan);
    assert_eq!(disk.files(), paths);
}
