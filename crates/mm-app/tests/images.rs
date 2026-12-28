//! Extra backgrounds, images of actors, and the size and format of images.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::fs;
use std::io::Cursor;

use common::world::{actor, id, movie, picture, show};
use common::{Fixture, fixture, movies_in, scrape, wait};
use mm_app::{DownloadedImage, Files, ImageChoice, ImageKind, Retry, ScrapeOptions};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, JobId, LibraryId};
use mm_domain::jobs::{ErrorCode, JobKind};
use mm_domain::library::LibraryKind;
use mm_domain::metadata::Provider;
use mm_domain::profile::MediaServer;
use mm_domain::scraped::ScrapedMovie;

const FOLDER: &str = "Movies/Heat (1995)";

/// "Heat" with five backgrounds and two actors.
fn heat() -> ScrapedMovie {
    let mut heat = movie("949", "Heat", 1995);
    let backdrop = |name: &str| picture(ArtworkKind::Fanart, &format!("https://images.test/{name}.jpg"));
    heat.artwork.extend(["narrow", "small", "a", "b", "c"].map(backdrop));
    heat.artwork.iter_mut().find(|image| image.url.contains("narrow")).unwrap().width = Some(640);
    heat.metadata.cast = ["Ada Marlow", "Tom Reed Jr."].map(actor).into();
    heat
}

fn png(width: u32, height: u32) -> DownloadedImage {
    let mut bytes = Cursor::new(Vec::new());
    image::RgbImage::new(width, height).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    DownloadedImage { bytes: bytes.into_inner(), kind: ImageKind::Png, width, height }
}

/// As wide as an extra background must be. Nobody decodes it.
fn wide(name: &str) -> (String, DownloadedImage) {
    let image = DownloadedImage { bytes: name.into(), kind: ImageKind::Jpeg, width: 1920, height: 1080 };
    (format!("https://images.test/{name}.jpg"), image)
}

/// "Heat" with these files, but with the id of another title.
fn matched_wrongly(files: &[(&str, &str)]) -> (Fixture, LibraryId) {
    let (fixture, library) = with_kodi(files);
    let mut heat = fixture.movie(library, "Heat");
    heat.metadata.ids = vec![id(Provider::Tmdb, "1")];
    fixture.store().save_movies(&[heat]).unwrap();
    (fixture, library)
}

/// The job that got the images, and its problems.
fn image_job(fixture: &Fixture) -> (JobId, Vec<ErrorCode>) {
    let jobs = fixture.app.jobs();
    let job = jobs.iter().rev().find(|job| job.progress.kind == JobKind::Artwork).unwrap().progress.id;
    (job, fixture.app.job_errors(job).into_iter().map(|error| error.code).collect())
}

fn with_kodi(files: &[(&str, &str)]) -> (Fixture, LibraryId) {
    let (fixture, library) = movies_in(files);
    fixture.change_profile(|profile| profile.servers = [MediaServer::Kodi].into());
    fixture.world.add_movie(heat());
    for (url, image) in ["a", "b", "c"].map(wide) {
        fixture.world.add_image(&url, image);
    }
    (fixture, library)
}

#[test]
fn nothing_more_is_downloaded_until_the_user_wants_it() {
    let (fixture, library) = with_kodi(&[("Heat (1995)/Heat.mkv", "video")]);
    assert_eq!(scrape(&fixture, library, "Heat"), []);
    assert_eq!(fixture.files(FOLDER), ["Heat-fanart.jpg", "Heat-poster.jpg", "Heat.mkv", "Heat.nfo"]);
}

#[test]
fn a_title_gets_as_many_wide_backdrops_as_wanted_and_keeps_those_of_the_user() {
    let (fixture, library) = with_kodi(&[("Heat (1995)/Heat.mkv", "video")]);
    fixture.change_profile(|profile| {
        profile.artwork.insert(ArtworkKind::Extrafanart);
        profile.extra_fanart_count = 2;
    });
    // Copied there since the last scan.
    fixture.write("Movies/Heat (1995)/extrafanart/fanart2.png", "mine");

    assert_eq!(scrape(&fixture, library, "Heat"), []);

    let of = |number: u32| fixture.read(&format!("{FOLDER}/extrafanart/fanart{number}.jpg"));
    assert_eq!((of(1), of(3)), ("a".to_owned(), "b".to_owned()));
    assert_eq!(fixture.read(&format!("{FOLDER}/extrafanart/fanart2.png")), "mine");
    assert_eq!(fixture.files(&format!("{FOLDER}/extrafanart")).len(), 3);
    assert!(fixture.world.downloads().iter().all(|url| !url.contains("narrow")), "its size was known before");
    let downloads = fixture.world.downloads().len();
    fixture.scan(library);
    scrape(&fixture, library, "Heat");
    assert_eq!((fixture.world.downloads().len(), fixture.world.trash().len()), (downloads, 0));
}

#[test]
fn another_match_takes_only_backdrops_the_app_may_have_written() {
    let files = [
        ("Heat (1995)/Heat.mkv", "video"),
        ("Heat (1995)/extrafanart/fanart1.jpg", "of another title"),
        ("Heat (1995)/extrafanart/fanart02.jpg", "not a name of the app"),
        ("Heat (1995)/extrafanart/holiday.jpg", "mine"),
        ("Heat (1995)/backdrop7.jpg", "of another server"),
    ];
    let (fixture, library) = matched_wrongly(&files);
    fixture.change_profile(|profile| profile.artwork = [ArtworkKind::Extrafanart].into());

    assert_eq!(scrape(&fixture, library, "Heat"), []);

    assert_eq!(fixture.world.trash(), ["backdrop7.jpg", "fanart1.jpg"]);
    assert_eq!(fixture.read(&format!("{FOLDER}/extrafanart/holiday.jpg")), "mine");
    assert_eq!(fixture.read(&format!("{FOLDER}/extrafanart/fanart1.jpg")), "a");
    assert_eq!(fixture.files(&format!("{FOLDER}/extrafanart")).len(), 5);
}

#[test]
fn backdrops_stay_when_there_are_no_better_ones() {
    let files = [("Heat (1995)/Heat.mkv", "video"), ("Heat (1995)/extrafanart/fanart1.jpg", "old")];
    let (fixture, library) = matched_wrongly(&files);
    fixture.change_profile(|profile| {
        profile.artwork = [ArtworkKind::Extrafanart].into();
        profile.extra_fanart_min_width = 4000;
    });

    assert_eq!(scrape(&fixture, library, "Heat"), []);

    assert!(!fixture.world.downloads().is_empty(), "their size is known only now");
    assert_eq!(fixture.world.trash(), Vec::<String>::new());
    assert_eq!(fixture.read(&format!("{FOLDER}/extrafanart/fanart1.jpg")), "old");
}

#[test]
fn a_job_replaces_no_image_the_library_does_not_know() {
    let (fixture, library) = with_kodi(&[("Heat (1995)/Heat.mkv", "video")]);
    fixture.change_profile(|profile| profile.artwork = [ArtworkKind::Poster].into());
    fixture.write(&format!("{FOLDER}/Heat-poster.jpg"), "mine");

    scrape(&fixture, library, "Heat");

    assert_eq!(image_job(&fixture).1, [ErrorCode::Changed]);

    assert_eq!(fixture.read(&format!("{FOLDER}/Heat-poster.jpg")), "mine");
    assert_eq!(fixture.world.trash(), Vec::<String>::new());
}

#[test]
fn another_try_knows_that_it_replaces_images() {
    let files = [("Heat (1995)/Heat.mkv", "video"), ("Heat (1995)/Heat-poster.jpg", "of another title")];
    let (fixture, library) = matched_wrongly(&files);
    fixture.change_profile(|profile| {
        profile.artwork = [ArtworkKind::Poster].into();
        profile.max_image_side = Some(30);
    });
    // It is too large and cannot be made smaller.
    fixture.world.add_image("https://images.test/949-poster.jpg", wide("damaged").1);
    scrape(&fixture, library, "Heat");

    let (job, errors) = image_job(&fixture);
    assert_eq!(errors.len(), 1);
    assert_eq!(fixture.app.retry_of(job), Some(Retry::Artwork { count: 1, replaces: true }));
    fixture.change_profile(|profile| profile.max_image_side = None);
    fixture.finish(fixture.app.retry_job(job, Files::Write).unwrap());
    assert_eq!(fixture.read(&format!("{FOLDER}/Heat-poster.jpg")), "damaged");
}

#[test]
fn images_the_user_picks_are_added_in_the_size_and_format_of_the_profile() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video"), ("Alone.mkv", "a"), ("Two.mkv", "bb")]);
    fixture.change_profile(|profile| {
        profile.servers = [MediaServer::Jellyfin, MediaServer::Kodi].into();
        (profile.max_image_side, profile.converts_to_jpeg) = (Some(30), true);
    });
    fixture.world.add_image("https://images.test/large.png", png(60, 40));
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    let add = |item, name: &str| {
        let image = ImageChoice::Url(format!("https://images.test/{name}"));
        wait(fixture.app.set_artwork(item, ArtworkKind::Extrafanart, image, Files::Write))
    };
    add(item, "large.png").unwrap();
    add(item, "second.jpg").unwrap();

    let files = ["backdrop1.jpg", "backdrop2.jpg", "extrafanart/fanart1.jpg", "extrafanart/fanart2.jpg"];
    assert_eq!(fixture.files(FOLDER), ["Heat.mkv"].into_iter().chain(files).collect::<Vec<_>>());
    let saved = image::load_from_memory(&fs::read(fixture.path(FOLDER).join("backdrop1.jpg")).unwrap()).unwrap();
    assert_eq!((saved.width(), saved.height()), (30, 20));

    let alone = ItemRef::Movie(fixture.movie(library, "Alone").id);
    assert!(add(alone, "second.jpg").is_err(), "among other movies nobody knows whose it is");

    wait(fixture.app.remove_artwork(item, ArtworkKind::Extrafanart, Files::Write)).unwrap();
    assert_eq!(fixture.files(FOLDER), ["Heat.mkv"]);
    assert!(!fixture.path(FOLDER).join("extrafanart").exists(), "it was empty");
}

#[test]
fn actors_get_images_unless_there_are_some() {
    let (fixture, library) = with_kodi(&[
        ("Heat (1995)/Heat.mkv", "video"),
        ("Heat (1995)/.actors/Ada_Marlow.png", "of another program"),
        ("Shared/Heat.mkv", "video!"),
        ("Shared/Other.mkv", "other"),
    ]);
    fixture.change_profile(|profile| {
        profile.actor_images = true;
        profile.artwork.clear();
    });
    let items: Vec<_> = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    let job = fixture.app.start_scrape(library, items, ScrapeOptions::default(), Files::Write);
    fixture.finish(job);

    assert_eq!(fixture.files(&format!("{FOLDER}/.actors")), ["Ada_Marlow.png", "Tom_Reed_Jr..jpg"]);
    assert_eq!(fixture.read(&format!("{FOLDER}/.actors/Ada_Marlow.png")), "of another program");
    assert!(!fixture.path("Movies/Shared/.actors").exists());
    assert_eq!(fixture.world.downloads(), ["https://images.test/Tom Reed Jr..jpg"]);
    scrape(&fixture, library, "Heat");
    assert_eq!((fixture.world.downloads().len(), fixture.world.trash().len()), (1, 0));
}

#[test]
fn guests_of_episodes_are_in_the_folder_of_the_show() {
    let fixture = fixture();
    fixture.write("Series/Dark (2017)/Season 1/Dark.S01E01.mkv", "video");
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    fixture.change_profile(|profile| {
        profile.servers.insert(MediaServer::Kodi);
        (profile.artwork, profile.actor_images) = ([].into(), true);
    });
    let mut dark = show(id(Provider::Tvmaze, "1"), "Dark", 2017, &[(1, 1, "Secrets"), (1, 2, "Lies")]);
    dark.metadata.cast = vec![actor("Ada Marlow")];
    dark.episodes[0].metadata.cast = vec![actor("Tom Reed"), actor("Ada Marlow")];
    dark.episodes[1].metadata.cast = vec![actor("Not Here")];
    fixture.world.add_tvmaze_show(dark);
    let item = ItemRef::Show(wait(fixture.app.shows(None)).unwrap()[0].id);

    let job = fixture.app.start_scrape(library, vec![item], ScrapeOptions::default(), Files::Write);

    assert_eq!(fixture.finish(job), []);
    assert_eq!(fixture.files("Series/Dark (2017)/.actors"), ["Ada_Marlow.jpg", "Tom_Reed.jpg"]);
}

#[cfg(unix)]
#[test]
fn a_link_leads_no_image_out_of_the_library() {
    let (fixture, library) = with_kodi(&[("Heat (1995)/Heat.mkv", "video")]);
    fixture.change_profile(|profile| {
        profile.artwork.clear();
        profile.actor_images = true;
    });
    scrape(&fixture, library, "Heat");
    fs::remove_dir_all(fixture.path(FOLDER).join(".actors")).unwrap();
    fs::create_dir(fixture.path("elsewhere")).unwrap();
    std::os::unix::fs::symlink(fixture.path("elsewhere"), fixture.path(FOLDER).join(".actors")).unwrap();
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);

    let errors = fixture.finish(fixture.app.start_artwork(library, vec![item], None));

    assert_eq!(errors, [("Heat".to_owned(), ErrorCode::InvalidPath)]);
    assert_eq!(fixture.files("elsewhere"), Vec::<String>::new());
}

#[cfg(target_os = "macos")]
#[test]
fn an_image_in_another_case_is_replaced_and_does_not_end_in_the_trash() {
    let old = ("Heat (1995)/Heat-Poster.jpg", "of another title");
    let (fixture, library) = matched_wrongly(&[("Heat (1995)/Heat.mkv", "video"), old]);
    fixture.change_profile(|profile| profile.artwork = [ArtworkKind::Poster].into());
    let poster = || fixture.read(&format!("{FOLDER}/Heat-Poster.jpg"));

    scrape(&fixture, library, "Heat");
    assert_eq!(image_job(&fixture).1, []);
    assert_ne!(poster(), "of another title");

    let (url, image) = wide("picked");
    fixture.world.add_image(&url, image);
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    wait(fixture.app.set_artwork(item, ArtworkKind::Poster, ImageChoice::Url(url), Files::Write)).unwrap();
    assert_eq!(poster(), "picked");
    assert_eq!(fixture.files(FOLDER), ["Heat-Poster.jpg", "Heat.mkv", "Heat.nfo"]);
}
