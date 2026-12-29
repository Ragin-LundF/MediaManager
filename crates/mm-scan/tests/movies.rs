//! Shapes of movie folders, most of them from tinyMediaManager's `testmovies`.

mod common;

use std::path::Path;

use common::{Library, all_files, movie, movies, role, videos};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::FileRole;
use mm_domain::library::LibraryKind;
use mm_domain::movies::MovieLayout;
use mm_scan::{MovieGroup, RootScan};

fn scan(files: &[&str]) -> RootScan {
    Library::new(LibraryKind::Movies, files).scan(&[])
}

fn parts(movie: &MovieGroup) -> Vec<Option<u8>> {
    movie.files.iter().filter(|file| file.role == FileRole::Video).map(|file| file.part).collect()
}

#[test]
fn everything_in_the_folder_of_a_movie_belongs_to_it() {
    let scan = scan(&[
        "Heat (1995)/film.mkv",
        "Heat (1995)/film.jpg",
        "Heat (1995)/film-trailer.mp4",
        "Heat (1995)/movie.nfo",
        "Heat (1995)/movieset-poster.jpg",
        "Heat (1995)/extrafanart/fanart1.jpg",
        "Heat (1995)/Subs/German.srt",
        "Heat (1995)/Sample/film.mkv",
        "Heat (1995)/extras/DVD extras/making of.mkv",
        "Heat (1995)/notes.txt",
    ]);
    let [movie] = &scan.movies[..] else { panic!("{scan:?}") };
    assert_eq!((movie.parsed.title.as_str(), movie.parsed.year), ("Heat", Some(1995)));
    assert_eq!((movie.folder.as_path(), movie.layout), (Path::new("Heat (1995)"), MovieLayout::OwnFolder));
    assert_eq!(movie.files.len(), 10);
    assert_eq!(videos(&movie.files), ["film.mkv"]);
    let role = |name: &str| role(&movie.files, &format!("Heat (1995)/{name}"));
    assert_eq!(role("film.jpg"), &FileRole::Artwork(ArtworkKind::Poster));
    assert_eq!(role("film-trailer.mp4"), &FileRole::Trailer);
    assert_eq!(role("movieset-poster.jpg"), &FileRole::Other);
    assert_eq!(role("Sample/film.mkv"), &FileRole::Sample);
    assert_eq!(role("extras/DVD extras/making of.mkv"), &FileRole::Extra);
}

#[test]
fn movies_in_one_folder_take_the_files_with_their_name() {
    let scan = scan(&[
        "Multi/Heat.mkv",
        "Multi/Heat-poster.jpg",
        "Multi/Heat 2.mkv",
        "Multi/Heat 2.de.srt",
        "Multi/Heat 2.jpg",
        "Multi/Heat 3-poster.jpg",
        "Multi/trailers/Heat-trailer.mkv",
        "Multi/poster.jpg",
        "Multi/extras/unknown.mkv",
    ]);
    assert_eq!(movies(&scan), [("Heat", vec!["Heat.mkv"]), ("Heat 2", vec!["Heat 2.mkv"])]);
    assert!(scan.movies.iter().all(|movie| movie.layout == MovieLayout::SharedFolder));
    let files = |title| {
        let files = &movie(&scan, title).files;
        files.iter().map(|file| file.path.to_str().unwrap()).collect::<Vec<_>>()
    };
    assert_eq!(files("Heat"), ["Multi/Heat.mkv", "Multi/Heat-poster.jpg", "Multi/trailers/Heat-trailer.mkv"]);
    assert_eq!(files("Heat 2"), ["Multi/Heat 2.mkv", "Multi/Heat 2.de.srt", "Multi/Heat 2.jpg"]);
    assert_eq!(scan.unassigned.len(), 1);
    assert_eq!(scan.unassigned[0].path, Path::new("Multi/extras/unknown.mkv"));
}

#[test]
fn films_of_a_series_are_never_parts() {
    let cases: [&[&str]; 7] = [
        &["Mixed/Dune - Part 1.mkv", "Mixed/Dune - Part 2.mkv"],
        &["Mixed/Dune - Teil 1.mkv", "Mixed/Dune - Teil 2.mkv"],
        &["Mixed/Dune (2021) - Part 1.mkv", "Mixed/Dune (2021) - Part 2.mkv"],
        &["Mixed/Dune (2021) Part One.mkv", "Mixed/Dune (2021) Part Two.mkv"],
        &["Dune - Part 1.mkv", "Dune - Part 2.mkv"],
        &["Dune Part 1/Dune.mkv", "Dune Part 2/Dune.mkv"],
        &["Star Wars/Star Wars - A New Hope.mkv", "Star Wars/Star Wars - Return of the Jedi.mkv"],
    ];
    for files in cases {
        assert_eq!(scan(files).movies.len(), 2, "{files:?}");
    }
    // Another film in the folder: it is no longer the folder of "Dune".
    assert_eq!(scan(&["Dune/Dune Part 1.mkv", "Dune/Dune Part 2.mkv", "Dune/Heat.mkv"]).movies.len(), 3);
}

#[test]
fn parts_in_the_folder_of_their_movie_are_one() {
    for files in [
        ["Kill Bill/Kill Bill - Part 1.mkv", "Kill Bill/Kill Bill - Part 2.mkv"],
        ["Das Boot (1981)/Das Boot Teil 1.mkv", "Das Boot (1981)/Das Boot Teil 2.mkv"],
        ["Amelie/Amelie-a.avi", "Amelie/Amelie-b.avi"],
    ] {
        let scan = scan(&files);
        assert_eq!(scan.movies.len(), 1, "{files:?}");
        assert_eq!(parts(&scan.movies[0]), [Some(1), Some(2)]);
    }
}

#[test]
fn disc_markers_always_stack() {
    let scan = scan(&[
        "rootStack CD1.avi",
        "rootStack CD2.avi",
        "rootStack-poster.png",
        "Potter/HP7 DH Part 1.avi",
        "Potter/HP7 DH Part 2 CD1.avi",
        "Potter/HP7 DH Part 2 CD2.avi",
    ]);
    assert_eq!(
        movies(&scan),
        [
            ("HP7 DH Part 1", vec!["HP7 DH Part 1.avi"]),
            ("HP7 DH Part 2", vec!["HP7 DH Part 2 CD1.avi", "HP7 DH Part 2 CD2.avi"]),
            ("rootStack", vec!["rootStack CD1.avi", "rootStack CD2.avi"]),
        ]
    );
    let stack = movie(&scan, "rootStack");
    assert_eq!(parts(stack), [Some(1), Some(2)]);
    assert_eq!(stack.files.len(), 3);
}

#[test]
fn folders_can_be_parts() {
    let scan = scan(&[
        "Braveheart DVD1/braveheart.avi",
        "Braveheart DVD2/braveheart.avi",
        "Titanic (1997)/CD1/titanic1.avi",
        "Titanic (1997)/CD2/titanic2.avi",
        "Titanic (1997)/poster.jpg",
    ]);
    let stack = movie(&scan, "Braveheart");
    assert_eq!((stack.folder.as_path(), parts(stack)), (Path::new("Braveheart DVD1"), vec![Some(1), Some(2)]));
    let stack = movie(&scan, "Titanic");
    assert_eq!((stack.folder.as_path(), parts(stack)), (Path::new("Titanic (1997)"), vec![Some(1), Some(2)]));
    assert_eq!((stack.parsed.year, stack.files.len(), scan.movies.len()), (Some(1997), 3, 2));
}

#[test]
fn versions_of_a_movie_have_labels() {
    let scan = scan(&[
        "Marvel/Captain.Marvel.2019.2160p.uhd.bluray.x265.mkv",
        "Marvel/Captain.Marvel.2019.1080p.BluRay.x264.mkv",
        "Heat (1995)/Heat (1995) - Director's Cut.mkv",
        "Heat (1995)/Heat (1995) - 1080p.mkv",
        "Heat (1995)/heat.720p.mkv",
        "singlefile/singlefile.avi",
        "singlefile/singlefile.mkv",
    ]);
    let versions = |title| {
        let files = movie(&scan, title).files.iter();
        files.map(|file| file.version.as_deref().unwrap_or("-")).collect::<Vec<_>>()
    };
    assert_eq!(scan.movies.len(), 3);
    assert_eq!(versions("Captain Marvel"), ["1080p", "2160p"]);
    assert_eq!(versions("Heat"), ["1080p", "Director's Cut", "720p"]);
    assert_eq!(versions("singlefile"), ["-", "-"]);
}

#[test]
fn a_disc_is_one_video() {
    let library = Library::new(
        LibraryKind::Movies,
        &[
            "Up (2009)/VIDEO_TS/VIDEO_TS.nfo",
            "Loose (2001)/VIDEO_TS.IFO",
            "Loose (2001)/VTS_01_1.VOB",
            "Dark (2002)/a.iso",
        ],
    );
    library.write("Up (2009)/VIDEO_TS/VIDEO_TS.IFO", "12");
    library.write("Up (2009)/VIDEO_TS/VTS_01_1.VOB", "345");
    library.write("Up (2009)/some/folder/video.mpg", "");
    library.write("Ran (1985)/BDMV/index.bdmv", "");
    library.write("Ran (1985)/BDMV/STREAM/00001.m2ts", "1234");
    library.write("Ran (1985)/CERTIFICATE/id.bdmv", "");
    let scan = library.scan(&[]);

    assert_eq!(scan.movies.len(), 4);
    let up = movie(&scan, "Up");
    assert_eq!((up.layout, up.files.len()), (MovieLayout::DvdFolder, 3));
    assert_eq!((up.files[0].path.as_path(), up.files[0].size), (Path::new("Up (2009)/VIDEO_TS"), 5));
    assert_eq!(role(&up.files, "Up (2009)/VIDEO_TS/VIDEO_TS.nfo"), &FileRole::Nfo);
    assert_eq!(role(&up.files, "Up (2009)/some/folder/video.mpg"), &FileRole::Extra);
    let ran = movie(&scan, "Ran");
    assert_eq!((ran.layout, ran.files.len(), ran.files[0].size), (MovieLayout::BlurayFolder, 1, 4));
    let loose = movie(&scan, "Loose");
    assert_eq!((loose.layout, videos(&loose.files)), (MovieLayout::OwnFolder, vec!["VIDEO_TS.IFO"]));
    assert_eq!(loose.files.len(), 2);
}

#[test]
fn a_blu_ray_without_its_folder_is_one_video_too() {
    let scan = scan(&[
        "Ran (1985)/index.bdmv",
        "Ran (1985)/MovieObject.bdmv",
        "Ran (1985)/STREAM/00001.m2ts",
        "Ran (1985)/STREAM/00002.m2ts",
        "Ran (1985)/BACKUP/index.bdmv",
        "Ran (1985)/poster.jpg",
    ]);
    assert_eq!(scan.movies.len(), 1);
    let ran = movie(&scan, "Ran");
    assert_eq!((ran.layout, videos(&ran.files)), (MovieLayout::OwnFolder, vec!["index.bdmv"]));
    assert_eq!(ran.files.len(), 6);
}

#[test]
fn folders_that_group_movies_give_no_title() {
    let scan = scan(&[
        "2010s/Inception.mkv",
        "2012/2012.mkv",
        "Western/WesternRoot.avi",
        "Western/Rio Bravo/Rio Bravo.avi",
        "Shorts/Presto/movie.mp4",
        "Shorts/Presto/trailer/trailer.mp4",
        "Empty/readme.txt",
    ]);
    let found: Vec<_> = scan.movies.iter().map(|movie| (movie.parsed.title.as_str(), movie.layout)).collect();
    let (own, shared) = (MovieLayout::OwnFolder, MovieLayout::SharedFolder);
    assert_eq!(
        found,
        [("Inception", shared), ("2012", own), ("Presto", own), ("WesternRoot", shared), ("Rio Bravo", own)]
    );
}

#[test]
fn ignored_files_and_folders_are_left_out() {
    let scan = scan(&[
        "Heat/Heat.mkv",
        "Heat/._Heat.mkv",
        "Heat/.DS_Store",
        // Left by a crash in the middle of a write.
        "Heat/.mm-write-a1b2c3.tmp",
        "Heat/@eaDir/Heat.mkv",
        "Heat/skipped/tmmignore",
        "Heat/skipped/x.mkv",
        ".hidden/x.mkv",
        "$RECYCLE.BIN/x.mkv",
        "#recycle/movie/x.mkv",
        "private/.nomedia",
        "private/deep/x.mkv",
        ".45/.45.mp4",
        "@buelos/film.avi",
    ]);
    let mut paths: Vec<_> = all_files(&scan).iter().map(|file| file.path.to_str().unwrap()).collect();
    paths.sort_unstable();
    assert_eq!(paths, [".45/.45.mp4", "@buelos/film.avi", "Heat/Heat.mkv"]);
}

#[test]
fn a_lone_film_in_a_folder_without_hints_gives_the_title_itself() {
    let scan = scan(&[
        "Adventure/Heat.mkv",
        "Adventure/Heat.nfo",
        // Year, general files, a file name without meaning, or a similar title: the folder is that of the film.
        "Alien (1979)/aln-x.mkv",
        "Casino/robbery.mkv",
        "Casino/movie.nfo",
        "Ronin/title_t00.mkv",
        "Matrix/The Matrix German.mkv",
    ]);
    let found: Vec<_> = scan.movies.iter().map(|movie| (movie.parsed.title.as_str(), movie.layout)).collect();
    let own = MovieLayout::OwnFolder;
    let expected =
        [("Heat", MovieLayout::SharedFolder), ("Alien", own), ("Casino", own), ("Matrix", own), ("Ronin", own)];
    assert_eq!(found, expected);
    assert_eq!(movie(&scan, "Heat").files.len(), 2);
}
