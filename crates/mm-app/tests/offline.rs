//! The offline library: how it follows the real one, what it never touches, and that an open one can only be read.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{Fixture, fixture, library, movies_in, wait};
use mm_app::{
    App, Error, Files, ImageChoice, OfflineFolder, OfflineState, ScrapeOptions, SearchQuery, Secret, TagRunId,
    TagWrites, ThumbnailWidth,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::commands::UserCommand;
use mm_domain::ids::{AlbumId, ItemRef, JobId, LibraryId};
use mm_domain::jobs::{ErrorCode, JobKind, JobState};
use mm_domain::library::LibraryKind;
use mm_domain::profile::MediaServer;
use mm_domain::rows::ImageRef;
use mm_domain::servers::ServerConnection;
use mm_domain::settings::ColorMode;

const LIBRARY: &str = "Offline/library.mmoffline";

fn picture(fixture: &Fixture, path: &str, width: u32) {
    let path = fixture.path(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    image::RgbImage::new(width, 40).save(path).unwrap();
}

/// Two movies with images, and an empty folder `Offline`.
fn with_images() -> (Fixture, LibraryId) {
    let fixture = fixture();
    for (movie, width) in [("Heat (1995)", 2000), ("Up (2009)", 300)] {
        fixture.write(&format!("Movies/{movie}/{movie}.mkv"), movie);
        picture(&fixture, &format!("Movies/{movie}/poster.jpg"), width);
    }
    picture(&fixture, "Movies/Heat (1995)/fanart.jpg", 2000);
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    fs::create_dir(fixture.path("Offline")).unwrap();
    (fixture, library)
}

/// Chooses the folder and fills it.
fn accept(fixture: &Fixture) -> PathBuf {
    let folder = wait(fixture.app.accept_offline_folder(fixture.path("Offline"))).unwrap();
    fixture.change_all_settings(|settings| settings.offline.folder = Some(folder.clone()));
    assert_eq!(update(fixture), []);
    folder
}

fn update(fixture: &Fixture) -> Vec<(String, ErrorCode)> {
    fixture.finish(fixture.app.update_offline_library(fixture.path("Offline")))
}

fn image_of(fixture: &Fixture, library: LibraryId, title: &str, kind: ArtworkKind) -> ImageRef {
    let movie = fixture.movie(library, title);
    let role = mm_domain::files::FileRole::Artwork(kind);
    let file = movie.files.iter().find(|file| file.role == role).unwrap();
    ImageRef { file_id: file.id, modified: file.modified }
}

fn name_of(image: ImageRef) -> String {
    format!("images/0000/{}-{}.jpg", image.file_id.0, image.modified.0)
}

fn width_of(path: &Path) -> u32 {
    image::image_dimensions(path).unwrap().0
}

fn open(folder: &Path) -> App {
    App::open_offline(folder).unwrap().0
}

fn movies_there(folder: &Path) -> Vec<String> {
    let mut titles: Vec<_> = wait(open(folder).movies(None)).unwrap().into_iter().map(|movie| movie.title).collect();
    titles.sort();
    titles
}

/// Without a change, no update follows.
fn is_complete(fixture: &Fixture) -> bool {
    fs::read_to_string(fixture.path("Offline/library.id")).unwrap().lines().count() == 2
}

/// Waits for what happens by itself.
fn until(what: &str, is_done: impl Fn() -> bool) {
    for _ in 0..3000 {
        if is_done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it never happens: {what}");
}

#[test]
fn a_chosen_folder_gets_the_library_and_small_images_and_later_only_what_is_new() {
    let (fixture, library) = with_images();
    let folder = accept(&fixture);
    let of = |title, kind| image_of(&fixture, library, title, kind);
    let heat = [of("Heat", ArtworkKind::Poster), of("Heat", ArtworkKind::Fanart)];
    let up = of("Up", ArtworkKind::Poster);
    let mut names = [heat[0], heat[1], up].map(name_of).to_vec();
    names.extend(["library.id", "library.mmoffline"].map(str::to_owned));
    names.sort();
    assert_eq!(fixture.files("Offline"), names);
    let widths = [heat[0], heat[1], up].map(|image| width_of(&folder.join(name_of(image))));
    assert_eq!(widths, [640, 1280, 300]);
    assert_eq!(movies_there(&folder), ["Heat", "Up"]);

    let inode = |image| fs::metadata(folder.join(name_of(image))).unwrap().ino();
    let before = inode(heat[0]);
    fs::write(folder.join(name_of(up)), "").unwrap();
    picture(&fixture, "Movies/Heat (1995)/clearlogo.png", 100);
    fixture.scan(library);
    assert_eq!(update(&fixture), []);
    assert_eq!(inode(heat[0]), before, "not written again");
    assert_eq!(width_of(&folder.join(name_of(up))), 300, "cut off, so it is made again");
    assert!(folder.join(name_of(of("Heat", ArtworkKind::Clearlogo))).exists());
    assert_eq!(fixture.files("Offline").len(), 6);
}

#[test]
fn changes_reach_the_folder_by_themselves_and_images_of_removed_titles_go() {
    let (fixture, library) = with_images();
    let folder = accept(&fixture);
    let gone = folder.join(name_of(image_of(&fixture, library, "Up", ArtworkKind::Poster)));
    fixture.app.keep_offline_library(Duration::from_millis(20), Duration::from_millis(20));

    let up = ItemRef::Movie(fixture.movie(library, "Up").id);
    fs::remove_dir_all(fixture.path("Movies/Up (2009)")).unwrap();
    wait(fixture.app.remove_items(vec![up])).unwrap();
    until("the image goes", || !gone.exists());
    fixture.write("Movies/Alien (1979)/Alien (1979).mkv", "a");
    fixture.scan(library);
    until("the new movie comes", || movies_there(&folder) == ["Alien", "Heat"]);
    assert!(
        fixture.app.jobs().iter().filter(|job| job.progress.kind == JobKind::Offline).skip(1).all(|job| job.is_quiet)
    );

    // Its drive is away for a while.
    let away = fixture.path("Away");
    fs::rename(&folder, &away).unwrap();
    wait(fixture.app.set_hidden(vec![ItemRef::Movie(fixture.movie(library, "Heat").id)], true)).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(!folder.exists());
    let before = fs::metadata(away.join("library.mmoffline")).unwrap().ino();
    fs::rename(&away, &folder).unwrap();
    until("the change arrives late", || {
        fs::metadata(folder.join("library.mmoffline")).is_ok_and(|file| file.ino() != before)
    });
}

#[test]
fn an_unmounted_drive_is_not_filled_at_its_place() {
    let (fixture, _) = with_images();
    let folder = accept(&fixture);
    fs::rename(&folder, fixture.path("Away")).unwrap();
    let label = folder.display().to_string();
    assert_eq!(wait(fixture.app.offline_library_state(folder.clone())).unwrap(), OfflineState::Away);
    for has_folder in [false, true] {
        assert_eq!(update(&fixture), [(label.clone(), ErrorCode::NotFound)]);
        assert_eq!(folder.exists(), has_folder, "the folder is never made");
        // Where a drive belongs on Linux.
        fs::create_dir_all(&folder).unwrap();
    }
    assert_eq!(fixture.files("Offline"), [""; 0]);
}

#[test]
fn only_images_of_the_app_are_ever_removed() {
    let (fixture, _) = with_images();
    let folder = accept(&fixture);
    fixture.write("Elsewhere/900000-1.jpg", "not ours");
    fixture.write("Elsewhere/target.jpg", "not ours");
    let foreign = [
        "holiday.jpg",
        "900000-1.jpg",
        "images/900000-1.jpg",
        "images/0000/holiday.jpg",
        "images/0000/900000-1.jpg",
        "images/0900/900000-1.jpeg",
        "images/0900/more/900000-1.jpg",
        "images/mine/900000-1.jpg",
    ];
    for file in foreign {
        fixture.write(&format!("Offline/{file}"), "not ours");
    }
    fixture.write("Offline/images/0900/900000-1.jpg", "ours");
    symlink(fixture.path("Elsewhere"), folder.join("images/0901")).unwrap();
    symlink(fixture.path("Elsewhere/target.jpg"), folder.join("images/0900/900001-1.jpg")).unwrap();
    assert_eq!(update(&fixture), []);

    assert!(!folder.join("images/0900/900000-1.jpg").exists());
    for file in foreign.map(|file| format!("Offline/{file}")).iter().map(String::as_str).chain([
        "Offline/images/0900/900001-1.jpg",
        "Elsewhere/900000-1.jpg",
        "Elsewhere/target.jpg",
    ]) {
        assert_eq!(fixture.read(file), "not ours", "{file}");
    }

    // The images lead somewhere else as a whole.
    fs::rename(folder.join("images"), fixture.path("Images")).unwrap();
    symlink(fixture.path("Images"), folder.join("images")).unwrap();
    let before = fixture.files("Images");
    assert_eq!(update(&fixture).len(), 1);
    assert_eq!(fixture.files("Images"), before);
}

#[test]
fn a_folder_with_something_else_or_of_the_app_is_refused() {
    let (fixture, _) = with_images();
    let check = |folder: &str| wait(fixture.app.check_offline_folder(fixture.path(folder)));
    let accept = |folder: &str| wait(fixture.app.accept_offline_folder(fixture.path(folder)));
    fixture.write("Offline/.DS_Store", "");
    fixture.write("Offline/Thumbs.db", "");
    assert_eq!(check("Offline").unwrap(), OfflineFolder::Empty);

    fs::create_dir(fixture.path("Movies/inside")).unwrap();
    fs::create_dir(fixture.path("data/inside")).unwrap();
    symlink(fixture.path("Movies/inside"), fixture.path("link")).unwrap();
    for folder in ["Movies", "Movies/inside", "link"] {
        assert!(matches!(check(folder), Err(Error::RootOverlaps { .. })), "{folder}");
        assert!(matches!(accept(folder), Err(Error::RootOverlaps { .. })), "{folder}");
    }
    assert!(matches!(check("."), Err(Error::RootOverlaps { .. })), "around");
    for folder in ["data", "data/inside"] {
        assert!(matches!(accept(folder), Err(Error::File(ErrorCode::InvalidPath))), "{folder}");
    }
    assert!(matches!(accept("gone"), Err(Error::File(ErrorCode::NotFound))));
    assert!(!fixture.path("gone").exists());
    fixture.write("Photos/holiday.jpg", "mine");
    assert!(matches!(accept("Photos"), Err(Error::FolderNotEmpty)));

    let folder = fixture.path("Offline");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    assert!(matches!(accept("Offline"), Err(Error::File(ErrorCode::PermissionDenied))));
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();

    accept("Offline").unwrap();
    fixture.write("Offline/images/0000/1-1.jpg", "an image");
    assert_eq!(check("Offline").unwrap(), OfflineFolder::Own);
    accept("Offline").unwrap();
    assert!(fixture.path("Offline/images/0000/1-1.jpg").exists());
    // One of another library: the same numbers can mean other files.
    fixture.write("Offline/library.id", "0123456789abcdef0123456789abcdef\n");
    assert_eq!(check("Offline").unwrap(), OfflineFolder::HasLibrary);
    accept("Offline").unwrap();
    assert!(!fixture.path("Offline/images/0000/1-1.jpg").exists());
    assert_eq!(check("Offline").unwrap(), OfflineFolder::Own);

    // A library that came later.
    let around = library("Around", LibraryKind::Movies, &[&folder]);
    wait(fixture.app.save_library(around)).unwrap();
    assert_eq!(update(&fixture), [(folder.display().to_string(), ErrorCode::InvalidPath)]);
}

#[test]
fn when_the_drive_takes_nothing_the_old_copy_stays_and_the_user_hears_it_once() {
    let (fixture, library) = with_images();
    let folder = accept(&fixture);
    let before = fs::read(fixture.path(LIBRARY)).unwrap();
    fs::set_permissions(folder.join("images/0000"), fs::Permissions::from_mode(0o555)).unwrap();
    fixture.app.keep_offline_library(Duration::from_millis(10), Duration::from_millis(10));
    let runs = || -> Vec<(JobState, bool)> {
        let jobs = fixture.app.jobs().into_iter().filter(|job| job.progress.kind == JobKind::Offline);
        jobs.map(|job| (job.progress.state, job.is_quiet)).filter(|(state, _)| *state == JobState::Failed).collect()
    };
    picture(&fixture, "Movies/Heat (1995)/clearlogo.png", 100);
    fixture.scan(library);
    until("the first failure", || runs().len() == 1);
    fixture.change_all_settings(|_| {});
    until("the second failure", || runs().len() == 2);
    assert_eq!(runs(), [(JobState::Failed, false), (JobState::Failed, true)]);
    assert!(fs::read(fixture.path(LIBRARY)).unwrap() == before);
    assert_eq!(movies_there(&folder), ["Heat", "Up"]);

    fs::set_permissions(folder.join("images/0000"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(update(&fixture), []);
}

#[test]
fn a_cancelled_update_leaves_the_copy_from_before() {
    let (fixture, library) = with_images();
    accept(&fixture);
    let before = fs::read(fixture.path(LIBRARY)).unwrap();
    for number in 0..60 {
        let movie = format!("Movies/Film {number} (2001)");
        fixture.write(&format!("{movie}/film.mkv"), &number.to_string());
        picture(&fixture, &format!("{movie}/poster.jpg"), 3000);
    }
    fixture.scan(library);
    let job = fixture.app.update_offline_library(fixture.path("Offline"));
    let has_begun =
        || fixture.app.jobs().iter().any(|status| status.progress.id == job && status.progress.total == Some(60));
    until("images are on their way", has_begun);
    fixture.app.cancel_job(job);
    assert_eq!(fixture.end_of(job), JobState::Cancelled);
    assert!(fs::read(fixture.path(LIBRARY)).unwrap() == before);
    assert_eq!(movies_there(&fixture.path("Offline")).len(), 2);
}

#[test]
fn images_come_from_the_offline_library_first_where_they_are_wide_enough() {
    let (fixture, library) = with_images();
    let folder = accept(&fixture);
    let [poster, fanart] =
        [ArtworkKind::Poster, ArtworkKind::Fanart].map(|kind| image_of(&fixture, library, "Heat", kind));
    // Other widths than the app would write tell where an image comes from.
    for (image, width) in [(poster, 500), (fanart, 1100)] {
        image::RgbImage::new(width, 40).save(folder.join(name_of(image))).unwrap();
    }
    let shown = |image, width| width_of(&fixture.app.thumbnail(image, width).unwrap().unwrap());
    assert_eq!(shown(poster, ThumbnailWidth::W640), 500);
    assert_eq!(shown(fanart, ThumbnailWidth::W1280), 1100);
    assert_eq!(shown(poster, ThumbnailWidth::W1280), 1280, "the original has more to show");

    fs::write(folder.join(name_of(poster)), "damaged").unwrap();
    assert_eq!(shown(poster, ThumbnailWidth::W320), 320);

    // What was on the screen once is shown again without either of them.
    fs::rename(&folder, fixture.path("Unplugged copy")).unwrap();
    fs::rename(fixture.path("Movies"), fixture.path("Unplugged")).unwrap();
    assert_eq!(shown(poster, ThumbnailWidth::W640), 500);
}

#[test]
fn images_of_a_drive_that_is_away_are_skipped_and_shown_from_the_offline_library() {
    let (fixture, library) = with_images();
    let folder = accept(&fixture);
    let heat = image_of(&fixture, library, "Heat", ArtworkKind::Poster);
    let up = image_of(&fixture, library, "Up", ArtworkKind::Poster);
    fs::remove_file(folder.join(name_of(up))).unwrap();
    fs::rename(fixture.path("Movies"), fixture.path("Unplugged")).unwrap();

    let shown = fixture.app.thumbnail(heat, ThumbnailWidth::W320).unwrap().unwrap();
    assert_eq!(width_of(&shown), 320);
    assert_eq!(fixture.app.thumbnail(up, ThumbnailWidth::W320).unwrap(), None);
    assert_eq!(update(&fixture), [(fixture.path("Movies").display().to_string(), ErrorCode::NotFound)]);
    assert!(folder.join(name_of(heat)).exists());
}

#[test]
fn the_copy_holds_nothing_that_leads_anywhere() {
    let (fixture, _) = with_images();
    fixture.change_all_settings(|settings| {
        let address = "http://plex.private.test".to_owned();
        settings.servers.insert(MediaServer::Plex, ServerConnection { address, ..ServerConnection::default() });
        let command =
            UserCommand { name: "private-command".to_owned(), program: "/bin/ls".into(), ..Default::default() };
        settings.commands = vec![command];
        settings.trailers.ytdlp_path = Some("/private-tools/yt-dlp".into());
        settings.appearance.color_mode = ColorMode::Dark;
        settings.default_profile.write_nfo = !settings.default_profile.write_nfo;
    });
    let folder = accept(&fixture);
    let content = fs::read(fixture.path(LIBRARY)).unwrap();
    let text = String::from_utf8_lossy(&content);
    for private in ["plex.private.test", "private-command", "private-tools", "no-ffprobe"] {
        assert!(!text.contains(private), "{private}");
    }
    let (real, copy) = (wait(fixture.app.settings()).unwrap(), wait(open(&folder).settings()).unwrap());
    assert_eq!((copy.appearance, copy.default_profile), (real.appearance, real.default_profile));
}

#[test]
fn an_offline_library_opens_beside_the_app_and_nothing_of_it_stays() {
    let (fixture, library) = with_images();
    fixture.write("data/looks.json", "{\"views\":1}");
    let folder = accept(&fixture);
    let heat = image_of(&fixture, library, "Heat", ArtworkKind::Fanart);
    let before = fixture.files("Offline");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();

    let (app, other) = (open(&folder), open(&folder));
    let data = app.folder().to_owned();
    assert_eq!(fs::read_to_string(data.join("looks.json")).unwrap(), "{\"views\":1}");
    assert!(app.offline_since().is_some() && fixture.app.offline_since().is_none());
    assert_eq!(wait(app.offline_roots()).unwrap().len(), 0);
    let shown = app.thumbnail(heat, ThumbnailWidth::W1280).unwrap().unwrap();
    assert!(shown.starts_with(&data));
    assert_eq!(width_of(&shown), 1280);
    wait(app.write_list(fixture.path("list.csv"), b"Heat".to_vec())).unwrap();
    assert_eq!(fixture.read("list.csv"), "Heat");

    assert!(app.finish(Duration::from_secs(5)));
    assert!(!data.exists() && other.folder().exists());
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(fixture.files("Offline"), before);
}

#[test]
fn what_is_no_offline_library_is_refused() {
    let (fixture, _) = with_images();
    let error = |content: &[u8]| {
        fs::write(fixture.path(LIBRARY), content).unwrap();
        App::open_offline(&fixture.path("Offline")).err().unwrap()
    };
    assert!(matches!(App::open_offline(&fixture.path("Offline")), Err(Error::NoOfflineLibrary)));
    assert!(matches!(App::open_offline(&fixture.path("gone")), Err(Error::NoOfflineLibrary)));
    wait(fixture.app.back_up(fixture.path("backup"))).unwrap();
    let backup = fs::read(fixture.path("backup")).unwrap();
    wait(fixture.app.accept_offline_folder(fixture.path("Offline"))).unwrap();
    let mut good = fs::read(fixture.path(LIBRARY)).unwrap();
    assert!(matches!(error(&good[..good.len() / 2]), Error::DamagedOfflineLibrary));
    assert!(matches!(error(b""), Error::DamagedOfflineLibrary));
    assert!(matches!(error(&backup), Error::DamagedOfflineLibrary));
    // `user_version` in the header of the file.
    good[60..64].copy_from_slice(&9999_u32.to_be_bytes());
    assert!(matches!(error(&good), Error::NewerDatabase));
}

#[test]
fn an_open_offline_library_changes_nothing_anywhere() {
    let (fixture, library_id) = movies_in(&[("Heat (1995)/Heat (1995).mkv", "a"), ("Heat (1995)/notes.txt", "b")]);
    picture(&fixture, "Movies/Heat (1995)/poster.jpg", 100);
    fixture.scan(library_id);
    fs::create_dir(fixture.path("Offline")).unwrap();
    let folder = accept(&fixture);
    let content = |files: &str| -> Vec<(String, Vec<u8>)> {
        fixture
            .files(files)
            .into_iter()
            .map(|file| (file.clone(), fs::read(fixture.path(files).join(file)).unwrap()))
            .collect()
    };
    let (media, copy) = (content("Movies"), content("Offline"));

    let app = open(&folder);
    let movie = wait(app.movie(fixture.movie(library_id, "Heat").id)).unwrap().unwrap();
    let state = || (wait(app.libraries()).unwrap(), wait(app.movie(movie.id)).unwrap(), wait(app.settings()).unwrap());
    let before = state();
    let (item, kind) = (ItemRef::Movie(movie.id), ArtworkKind::Poster);

    // The database.
    let mut changed = movie.clone();
    changed.metadata.title = "Cold".to_owned();
    for files in [Files::Write, Files::AppOnly] {
        assert!(matches!(wait(app.save_movie(movie.clone(), changed.clone(), files)), Err(Error::ReadOnly)));
    }
    assert!(matches!(wait(app.set_hidden(vec![item], true)), Err(Error::ReadOnly)));
    assert!(matches!(wait(app.remove_items(vec![item])), Err(Error::ReadOnly)));
    assert!(matches!(wait(app.remove_library(library_id)), Err(Error::ReadOnly)));
    let more = library("More", LibraryKind::Movies, &[&fixture.path("Offline")]);
    assert!(matches!(wait(app.save_library(more)), Err(Error::ReadOnly)));
    let mut settings = wait(app.settings()).unwrap();
    settings.offline.folder = Some(fixture.path("Movies"));
    assert!(matches!(wait(app.save_settings(settings)), Err(Error::ReadOnly)));
    // Media files.
    let image = ImageChoice::File(fixture.path("Movies/Heat (1995)/poster.jpg"));
    assert!(wait(app.set_artwork(item, kind, image, Files::Write)).is_err());
    assert!(wait(app.remove_artwork(item, kind, Files::Write)).is_err());
    let tags = wait(app.preview_tags(AlbumId(1), None, std::sync::Arc::default()));
    assert!(matches!(tags, Err(Error::ReadOnly)));
    assert!(matches!(wait(app.remove_tag_backups()), Err(Error::ReadOnly)));
    // Another offline library.
    fs::create_dir(fixture.path("Second")).unwrap();
    assert!(matches!(wait(app.accept_offline_folder(fixture.path("Second"))), Err(Error::ReadOnly)));
    // The keychain and the network.
    assert!(matches!(wait(app.set_api_key(Secret::Subtitles, "key".to_owned())), Err(Error::Keychain)));
    let connection = ServerConnection { address: "http://127.0.0.1:9".to_owned(), ..ServerConnection::default() };
    assert!(matches!(wait(app.test_server(MediaServer::Kodi, connection)), Err(Error::ReadOnly)));
    assert!(wait(app.trakt_code()).is_err());
    let query = SearchQuery { title: "Heat".to_owned(), year: None, runtime_minutes: None, ..SearchQuery::default() };
    assert!(wait(app.search(item, query)).map_or(true, |found| found.is_empty()));
    // Jobs, with them programs of the user.
    let touch = UserCommand {
        program: "/usr/bin/touch".into(),
        arguments: vec![fixture.path("touched").display().to_string()],
        is_allowed: true,
        ..UserCommand::default()
    };
    let items = || vec![item];
    let plan = wait(app.preview_rename(library_id, items())).unwrap();
    let jobs: Vec<JobId> = vec![
        app.start_scan(library_id),
        app.start_probe(library_id),
        app.start_scrape(library_id, items(), ScrapeOptions::default(), Files::Write),
        app.start_artwork(library_id, items(), None),
        app.start_nfo_write(library_id, items(), true, Files::Write),
        app.start_trash(library_id, items(), Files::Write),
        app.start_version_trash(library_id, item, mm_domain::ids::MediaFileId(1), Files::Write),
        app.start_rename(library_id, plan),
        app.start_trailers(library_id, items()),
        app.start_subtitles(library_id, items()),
        app.start_command(library_id, items(), touch),
        app.start_kind_change(library_id, items()),
        app.start_tag_write(TagWrites::sample(library_id, AlbumId(1), Vec::new())),
        app.start_tag_restore(TagRunId(1)),
        app.update_offline_library(folder.clone()),
    ];
    let is_cancelled =
        |id: &JobId| app.jobs().iter().any(|job| job.progress.id == *id && job.progress.state == JobState::Cancelled);
    assert!(jobs.iter().all(is_cancelled));
    app.scan_by_itself(std::collections::HashMap::new(), mm_app::Patience::default());

    assert_eq!(state(), before);
    drop(app);
    assert_eq!((content("Movies"), content("Offline")), (media, copy));
    assert!(!fixture.path("touched").exists());
}

/// All files of the offline library with their content.
fn content(fixture: &Fixture) -> Vec<(String, Vec<u8>)> {
    let read = |file: String| (file.clone(), fs::read(fixture.path("Offline").join(file)).unwrap());
    fixture.files("Offline").into_iter().map(read).collect()
}

#[test]
fn an_offline_library_of_another_app_at_the_same_place_is_left_alone() {
    let ((fixture, library), (other, _)) = (with_images(), with_images());
    let folder = accept(&fixture);
    accept(&other);
    fs::rename(&folder, fixture.path("Own stick")).unwrap();
    fs::rename(other.path("Offline"), &folder).unwrap();
    let before = content(&fixture);

    fixture.app.keep_offline_library(Duration::from_millis(10), Duration::from_millis(10));
    picture(&fixture, "Movies/Heat (1995)/clearlogo.png", 100);
    fixture.scan(library);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(update(&fixture), [(folder.display().to_string(), ErrorCode::NotFound)]);
    assert_eq!(content(&fixture), before);
    assert_eq!(wait(fixture.app.offline_library_state(folder.clone())).unwrap(), OfflineState::Foreign);
    let heat = image_of(&fixture, library, "Heat", ArtworkKind::Poster);
    fs::rename(fixture.path("Movies"), fixture.path("Unplugged")).unwrap();
    // As if the file had the same number and time there.
    fs::write(folder.join(name_of(heat)), fs::read(fixture.path("Own stick").join(name_of(heat))).unwrap()).unwrap();
    assert_eq!(fixture.app.thumbnail(heat, ThumbnailWidth::W320).unwrap(), None);

    fs::rename(&folder, fixture.path("Other stick")).unwrap();
    fs::rename(fixture.path("Own stick"), &folder).unwrap();
    assert!(fixture.app.thumbnail(heat, ThumbnailWidth::W320).unwrap().is_some());
}

#[test]
fn choosing_the_own_folder_again_keeps_the_images_also_while_the_originals_are_away() {
    let (fixture, _) = with_images();
    accept(&fixture);
    let images = fixture.files("Offline/images");
    fs::rename(fixture.path("Movies"), fixture.path("Unplugged")).unwrap();
    wait(fixture.app.accept_offline_folder(fixture.path("Offline"))).unwrap();
    assert_eq!(fixture.files("Offline/images"), images);
    assert!(!is_complete(&fixture), "the images were not looked at");
}

#[test]
fn a_copy_without_all_images_does_not_count_as_complete() {
    let (fixture, _) = with_images();
    let poster = fixture.path("Movies/Up (2009)/poster.jpg");
    // As if the drive went away in the middle.
    fs::set_permissions(&poster, fs::Permissions::from_mode(0o000)).unwrap();
    wait(fixture.app.accept_offline_folder(fixture.path("Offline"))).unwrap();
    assert_eq!(update(&fixture).len(), 1);
    assert!(!is_complete(&fixture));
    fs::set_permissions(&poster, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(update(&fixture), []);
    assert!(is_complete(&fixture));
}

#[test]
fn replacing_another_library_that_fails_halfway_never_takes_its_images_for_own_ones() {
    let ((fixture, _), (other, _)) = (with_images(), with_images());
    accept(&other);
    fs::remove_dir(fixture.path("Offline")).unwrap();
    fs::rename(other.path("Offline"), fixture.path("Offline")).unwrap();
    let before = content(&fixture);
    let allow = |folder: &str, mode| {
        fs::set_permissions(fixture.path(folder), fs::Permissions::from_mode(mode)).unwrap();
    };
    let accept_again = || wait(fixture.app.accept_offline_folder(fixture.path("Offline")));

    allow("Offline", 0o555);
    assert!(accept_again().is_err());
    allow("Offline", 0o755);
    assert!(content(&fixture) == before, "the database cannot be written, so all is as it was");

    allow("Offline/images/0000", 0o555);
    assert!(accept_again().is_err());
    allow("Offline/images/0000", 0o755);
    assert!(!fixture.path("Offline/library.id").exists(), "nor is it still that of the other app");
    assert_eq!(update(&fixture).len(), 1, "still not ours");

    accept_again().unwrap();
    assert!(!fixture.files("Offline").iter().any(|file| file.starts_with("images")));
    assert_eq!(update(&fixture), []);
}

#[test]
fn after_a_restored_backup_the_folder_has_to_be_chosen_again() {
    let (fixture, _) = with_images();
    wait(fixture.app.back_up(fixture.path("backup"))).unwrap();
    accept(&fixture);
    let before = content(&fixture);
    wait(fixture.app.read_backup(fixture.path("backup"))).unwrap();
    wait(fixture.app.accept_backup()).unwrap();
    let fixture = fixture.reopen();
    assert_eq!(wait(fixture.app.settings()).unwrap().offline.folder, Some(fixture.path("Offline")));
    assert_eq!(update(&fixture).len(), 1, "a new file can have the number of an old one");
    assert_eq!(content(&fixture), before);
    fixture.write("Offline/images/0000/1-1.jpg", "of a file from before");
    accept(&fixture);
    assert!(!fixture.path("Offline/images/0000/1-1.jpg").exists());
}

#[test]
fn renames_are_not_in_the_copy() {
    let (fixture, library) = movies_in(&[("Heat 1995/heat.mkv", "a")]);
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    let plan = wait(fixture.app.preview_rename(library, vec![item])).unwrap();
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    assert_eq!(wait(fixture.app.rename_runs()).unwrap().len(), 1);
    fs::create_dir(fixture.path("Offline")).unwrap();
    let folder = accept(&fixture);
    assert_eq!(wait(open(&folder).rename_runs()).unwrap().len(), 0);
    let content = fs::read(fixture.path(LIBRARY)).unwrap();
    assert!(!String::from_utf8_lossy(&content).contains("Heat 1995/"), "nor in unused parts of the file");
    assert_eq!(wait(fixture.app.rename_runs()).unwrap().len(), 1);
}

#[test]
fn what_a_crash_left_goes_but_nothing_that_can_be_in_work() {
    let (fixture, _) = with_images();
    accept(&fixture);
    let copies = |fixture: &Fixture| fixture.files("data").iter().filter(|file| file.contains("copy-")).count();
    assert_eq!(copies(&fixture), 0);
    let old = std::time::SystemTime::now() - Duration::from_hours(2);
    let left = [".mm-write-a1B2c3.tmp", "images/0000/.mm-write-a1B2c3.tmp"];
    let stays = [".mm-write-mine.tmp", "images/mine/.mm-write-a1B2c3.tmp", ".mm-write-a1B2c3.txt"];
    for file in left.iter().chain(&stays) {
        fixture.write(&format!("Offline/{file}"), "x");
        let file = fs::File::options().write(true).open(fixture.path("Offline").join(file)).unwrap();
        file.set_modified(old).unwrap();
    }
    fixture.write("Offline/.mm-write-d4e5f6.tmp", "in work");
    assert_eq!(update(&fixture), []);
    let is_there = |file: &&str| fixture.path("Offline").join(file).exists();
    assert!(!left.iter().any(is_there));
    assert!(stays.iter().all(is_there) && is_there(&".mm-write-d4e5f6.tmp"));

    fixture.write("data/.copy-a1B2c3/library.db", "a whole library");
    fixture.write("data/copy-of-mine/library.db", "not ours");
    let fixture = fixture.reopen();
    assert!(!fixture.path("data/.copy-a1B2c3").exists() && fixture.path("data/copy-of-mine/library.db").exists());
}

#[test]
fn without_a_change_that_matters_there_is_no_update_also_after_the_start() {
    let (fixture, library) = with_images();
    accept(&fixture);
    let fixture = fixture.reopen();
    let runs = || fixture.app.jobs().iter().filter(|job| job.progress.kind == JobKind::Offline).count();
    fixture.app.keep_offline_library(Duration::from_millis(10), Duration::from_millis(10));
    let nothing_happens = || {
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(runs(), 0);
    };
    nothing_happens();
    fixture.change_all_settings(|settings| settings.offline.last_opened = Some("/elsewhere".into()));
    fixture.scan(library);
    nothing_happens();
    fixture.change_all_settings(|settings| settings.appearance.color_mode = ColorMode::Dark);
    until("the appearance arrives", || runs() == 1);
}
