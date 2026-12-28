#![allow(clippy::assert_is_empty, clippy::type_complexity, reason = "short tables")]

mod common;

use common::movie;
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, SubtitleTags};
use mm_domain::library::LibraryKind;
use mm_domain::movies::MovieLayout;
use mm_domain::profile::{MediaServer, Profile};
use mm_naming::names::*;
use mm_parser::classify;

const KINDS: [ArtworkKind; 12] = [
    ArtworkKind::Poster,
    ArtworkKind::Fanart,
    ArtworkKind::Banner,
    ArtworkKind::Landscape,
    ArtworkKind::Thumb,
    ArtworkKind::Clearlogo,
    ArtworkKind::Clearart,
    ArtworkKind::Disc,
    ArtworkKind::Characterart,
    ArtworkKind::Keyart,
    ArtworkKind::Squareart,
    ArtworkKind::Extrafanart,
];
const K: &[MediaServer] = &[MediaServer::Kodi];
const J: &[MediaServer] = &[MediaServer::Jellyfin];
const E: &[MediaServer] = &[MediaServer::Emby];
const P: &[MediaServer] = &[MediaServer::Plex];
const JEP: &[MediaServer] = &[MediaServer::Jellyfin, MediaServer::Emby, MediaServer::Plex];
const ALL: &[MediaServer] = &[MediaServer::Kodi, MediaServer::Jellyfin, MediaServer::Emby, MediaServer::Plex];

fn profile(servers: &[MediaServer]) -> Profile {
    Profile { servers: servers.iter().copied().collect(), ..Profile::default() }
}

fn image(kind: ArtworkKind) -> Image<'static> {
    Image { kind, extension: "jpg", number: 2 }
}

fn place(layout: MovieLayout, bases: &[&str]) -> MoviePlace {
    MoviePlace { layout, bases: bases.iter().map(|base| (*base).to_owned()).collect() }
}

fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names
}

#[test]
fn movie_artwork_per_server() {
    use ArtworkKind as A;
    let own = place(MovieLayout::OwnFolder, &["Heat (1995)"]);
    let cases: [(&[MediaServer], A, &[&str]); 19] = [
        (K, A::Poster, &["Heat (1995)-poster.jpg"]),
        (P, A::Poster, &["poster.jpg"]),
        (JEP, A::Poster, &["Heat (1995)-poster.jpg", "poster.jpg"]),
        (J, A::Fanart, &["Heat (1995)-fanart.jpg"]),
        (E, A::Fanart, &["fanart.jpg"]),
        (JEP, A::Fanart, &["Heat (1995)-fanart.jpg", "fanart.jpg"]),
        (JEP, A::Banner, &["Heat (1995)-banner.jpg"]),
        (P, A::Banner, &[]),
        (JEP, A::Clearlogo, &["Heat (1995)-clearlogo.jpg", "clearlogo.jpg"]),
        (J, A::Clearart, &[]),
        (E, A::Clearart, &["Heat (1995)-clearart.jpg"]),
        (ALL, A::Disc, &["Heat (1995)-disc.jpg"]),
        (JEP, A::Landscape, &["Heat (1995)-landscape.jpg"]),
        (ALL, A::Keyart, &["Heat (1995)-keyart.jpg"]),
        (ALL, A::Squareart, &["square.jpg"]),
        (ALL, A::Extrafanart, &["backdrop2.jpg", "extrafanart/fanart2.jpg"]),
        (P, A::Extrafanart, &[]),
        (ALL, A::Characterart, &[]),
        (&[], A::Poster, &[]),
    ];
    for (servers, kind, expected) in cases {
        assert_eq!(sorted(movie_artwork(&profile(servers), &own, image(kind))), expected, "{servers:?} {kind:?}");
    }
}

#[test]
fn movie_names_depend_on_the_folder() {
    let jep = profile(JEP);
    let shared = place(MovieLayout::SharedFolder, &["Heat (1995)"]);
    assert_eq!(movie_artwork(&jep, &shared, image(ArtworkKind::Fanart)), ["Heat (1995)-fanart.jpg"]);
    assert!(movie_artwork(&jep, &shared, image(ArtworkKind::Extrafanart)).is_empty());

    let versions = place(MovieLayout::OwnFolder, &["Heat - 1080p", "Heat - 4K"]);
    assert_eq!(movie_artwork(&jep, &versions, image(ArtworkKind::Banner)), ["banner.jpg"]);
    assert_eq!(movie_nfo(&jep, &versions), ["Heat - 1080p.nfo", "Heat - 4K.nfo"]);

    let disc = place(MovieLayout::BlurayFolder, &["index"]);
    assert_eq!(movie_artwork(&jep, &disc, image(ArtworkKind::Poster)), ["poster.jpg"]);
    assert_eq!(movie_nfo(&jep, &disc), ["movie.nfo"]);
    assert_eq!(movie_nfo(&profile(ALL), &disc), ["movie.nfo", "BDMV/index.nfo"]);
    assert_eq!(movie_trailer(&disc, "MP4").as_deref(), Some("movie-trailer.mp4"));
    assert_eq!(movie_trailer(&shared, "mp4").as_deref(), Some("Heat (1995)-trailer.mp4"));
}

#[test]
fn names_of_the_user_replace_those_of_the_servers() {
    let mut jep = profile(JEP);
    let names = ["folder", "<base>.cover", "FOLDER", "../../x", ""].map(str::to_owned).to_vec();
    jep.artwork_names.insert(ArtworkKind::Poster, names);
    let poster = image(ArtworkKind::Poster);
    let own = place(MovieLayout::OwnFolder, &["Heat"]);
    assert_eq!(movie_artwork(&jep, &own, poster), ["folder.jpg", "Heat.cover.jpg", "....x.jpg"]);
    let shared = place(MovieLayout::SharedFolder, &["Heat"]);
    assert_eq!(movie_artwork(&jep, &shared, poster), ["Heat-poster.jpg", "Heat.cover.jpg"]);
    assert_eq!(show_artwork(&jep, poster), ["folder.jpg", "....x.jpg"]);
}

#[test]
fn season_artwork_per_server() {
    use ArtworkKind as A;
    let cases: [(&[MediaServer], u32, Option<&str>, A, &[&str]); 10] = [
        (K, 1, Some("Season 01"), A::Poster, &["season01-poster.jpg"]),
        (J, 1, Some("Season 01"), A::Poster, &["Season 01/poster.jpg"]),
        (P, 1, Some("Season 01"), A::Poster, &["Season 01/Season01.jpg"]),
        (P, 0, Some("Specials"), A::Poster, &["Specials/season-specials-poster.jpg"]),
        (E, 0, Some("Specials"), A::Poster, &["season-specials-poster.jpg"]),
        (JEP, 12, Some("S"), A::Fanart, &["S/backdrop.jpg", "season12-fanart.jpg"]),
        (JEP, 100, None, A::Poster, &["season100-poster.jpg"]),
        (P, 1, None, A::Banner, &[]),
        (JEP, 0, None, A::Landscape, &["season-specials-landscape.jpg"]),
        (ALL, 1, Some("S"), A::Clearlogo, &[]),
    ];
    for (servers, season, folder, kind, expected) in cases {
        let names = sorted(season_artwork(&profile(servers), season, folder, image(kind)));
        assert_eq!(names, expected, "{servers:?} {season} {kind:?}");
    }
    assert_eq!(season_nfo(&profile(JEP), Some("Season 01")).as_deref(), Some("Season 01/season.nfo"));
    assert_eq!(season_nfo(&profile(JEP), None), None);
    assert_eq!(season_nfo(&profile(&[MediaServer::Plex, MediaServer::Kodi]), Some("Season 01")), None);
}

#[test]
fn other_names() {
    let thumb = Image { kind: ArtworkKind::Thumb, extension: "JPEG", number: 1 };
    assert_eq!(
        sorted(episode_artwork(&profile(ALL), "Dark - S01E01-E02", thumb)),
        ["Dark - S01E01-E02-thumb.jpg", "Dark - S01E01-E02.jpg"]
    );
    assert_eq!(episode_artwork(&profile(P), "Dark - S01E01", thumb), ["Dark - S01E01.jpg"]);
    assert_eq!(show_artwork(&profile(ALL), image(ArtworkKind::Poster)), ["poster.jpg"]);
    assert_eq!(set_artwork(&profile(JEP), image(ArtworkKind::Poster)), ["poster.jpg"]);
    assert!(set_artwork(&profile(P), image(ArtworkKind::Poster)).is_empty());
    assert_eq!(set_nfo(&profile(ALL)), ["collection.nfo", "set.nfo"]);
    assert_eq!(set_folder("Alien/Predator: Saga"), "AlienPredator - Saga");
}

#[test]
fn subtitle_names_are_read_back() {
    for (language, forced, sdh, expected) in [
        (Some("de"), true, false, "Heat (1995).de.forced.srt"),
        (Some("en"), false, true, "Heat (1995).en.sdh.srt"),
        (None, false, false, "Heat (1995).srt"),
    ] {
        let tags = SubtitleTags { language: language.map(str::to_owned), forced, sdh };
        assert_eq!(subtitle_name("Heat (1995)", &tags, "srt"), expected);
        assert_eq!(classify(expected, LibraryKind::Movies), FileRole::Subtitle(tags));
    }
}

/// Scan and import must understand every name that gets written.
#[test]
fn written_artwork_is_recognized() {
    let videos = ["Season 01/Dark - S01E01.mkv", "Season 01/Dark - S01E02.mkv"];
    let bases = ["Heat (1995)".to_owned()];
    let mut custom = profile(ALL);
    custom.artwork_names.insert(ArtworkKind::Poster, vec!["front".to_owned(), "<base>_front".to_owned()]);
    custom.artwork_names.insert(ArtworkKind::Extrafanart, vec!["scene view".to_owned()]);
    custom.artwork_names.insert(ArtworkKind::Thumb, vec!["<base> still".to_owned()]);
    for profile in [profile(ALL), custom] {
        for kind in KINDS {
            for layout in [MovieLayout::OwnFolder, MovieLayout::SharedFolder, MovieLayout::DvdFolder] {
                for name in movie_artwork(&profile, &place(layout, &["Heat (1995)"]), image(kind)) {
                    assert_eq!(recognize_movie_image(&profile, &name, &bases), Some(kind), "{name}");
                }
            }
            for name in show_artwork(&profile, image(kind)) {
                let expected = ShowImage { kind, owner: ImageOwner::Show };
                assert_eq!(recognize_show_image(&profile, &name, &videos), Some(expected), "{name}");
            }
            for (season, folder) in [(0, Some("Specials")), (1, Some("Season 01")), (2, None)] {
                for name in season_artwork(&profile, season, folder, image(kind)) {
                    let expected = ShowImage { kind, owner: ImageOwner::Season(season) };
                    assert_eq!(recognize_show_image(&profile, &name, &videos), Some(expected), "{name}");
                }
            }
            for name in episode_artwork(&profile, "Dark - S01E02", image(kind)) {
                let expected = ShowImage { kind, owner: ImageOwner::Episode(1) };
                let name = format!("Season 01/{name}");
                assert_eq!(recognize_show_image(&profile, &name, &videos), Some(expected), "{name}");
            }
        }
    }
}

#[test]
fn foreign_names_are_recognized() {
    let profile = profile(JEP);
    let bases = ["Heat (1995)".to_owned()];
    let movie = |path| recognize_movie_image(&profile, path, &bases);
    assert_eq!(movie("heat (1995).JPG"), Some(ArtworkKind::Poster));
    assert_eq!(movie("holiday.jpg"), None);
    assert_eq!(movie("Extras/poster.jpg"), None);
    assert_eq!(movie("Heat (1995).nfo"), None);

    let show = |path| recognize_show_image(&profile, path, &["Season 1/a.mkv", "Season 1/a b.mkv"]);
    let image = |kind, owner| Some(ShowImage { kind, owner });
    assert_eq!(show("Season 1/folder.jpg"), image(ArtworkKind::Poster, ImageOwner::Season(1)));
    assert_eq!(show("Season 1/a b.tbn"), image(ArtworkKind::Thumb, ImageOwner::Episode(1)));
    assert_eq!(show("Season 1/metadata/a.jpg"), image(ArtworkKind::Thumb, ImageOwner::Episode(0)));
    assert_eq!(show("extrafanart/x.jpg"), image(ArtworkKind::Extrafanart, ImageOwner::Show));
    assert_eq!(show("season-all-poster.jpg"), None);
    assert_eq!(show("somewhere/poster.jpg"), None);
}

#[test]
fn bases_of_a_movie_leave_out_the_parts() {
    let mut film =
        movie(1, "Heat", 1995, "Heat", &["Heat cd1.avi", "Heat cd2.avi", "Heat - 4K.mkv", "Heat-trailer.mp4"]);
    film.files[0].part = Some(1);
    film.files[1].part = Some(2);
    film.files[2].version = Some("4K".to_owned());
    assert_eq!(MoviePlace::of(&film).bases, ["Heat", "Heat - 4K"]);
}

#[test]
fn only_kodi_reads_images_of_actors_and_a_name_is_never_a_path() {
    let kodi = profile(&[MediaServer::Kodi]);
    let name = |name: &str| actor_image(&kodi, name, "jpg");
    assert_eq!(name("Ada Marlow").as_deref(), Some(".actors/Ada_Marlow.jpg"));
    assert_eq!(name("Tom Reed Jr.").as_deref(), Some(".actors/Tom_Reed_Jr..jpg"));
    assert_eq!(name("../../a/b\\c:d").as_deref(), Some(".actors/abcd.jpg"));
    assert_eq!((name(".."), name(" / "), name("")), (None, None, None));
    assert!(name(&"x".repeat(999)).unwrap().len() < 255);
    assert_eq!(actor_image(&Profile::default(), "Ada Marlow", "jpg"), None);
}
