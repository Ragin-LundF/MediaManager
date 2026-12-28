//! Libraries, settings and API keys.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::fs;

use common::{fixture, library, wait};
use mm_app::{App, AppEvent, Error};
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_domain::metadata::Provider;
use mm_domain::rows::AttentionFlag;

#[cfg(unix)]
#[test]
fn a_folder_belongs_to_one_library_however_it_is_written() {
    let fixture = fixture();
    let movies = fixture.add_library("Movies", LibraryKind::Movies);
    fs::create_dir(fixture.path("Movies/Kids")).unwrap();
    std::os::unix::fs::symlink(fixture.path("Movies/Kids"), fixture.path("link")).unwrap();

    let stored = wait(fixture.app.libraries()).unwrap();
    assert_eq!(stored[0].roots[0].path, fixture.path("Movies").canonicalize().unwrap());
    let nested = wait(fixture.app.save_library(library("Kids", LibraryKind::Movies, &[&fixture.path("link")])));
    assert!(matches!(nested, Err(Error::RootOverlaps { library, .. }) if library == "Movies"));

    let gone = wait(fixture.app.save_library(library("Kids", LibraryKind::Movies, &[&fixture.path("nowhere")])));
    assert!(matches!(gone, Err(Error::RootUnreachable { code: ErrorCode::NotFound, .. })));
    assert!(matches!(wait(fixture.app.save_library(library("Kids", LibraryKind::Tv, &[]))), Err(Error::NoRoots)));

    // An offline folder does not keep the user from changing the name.
    let mut renamed = stored[0].clone();
    renamed.name = "Films".to_owned();
    fs::rename(fixture.path("Movies"), fixture.path("Elsewhere")).unwrap();
    assert_eq!(wait(fixture.app.save_library(renamed)).unwrap(), movies);
    assert_eq!(wait(fixture.app.libraries()).unwrap()[0].name, "Films");
}

#[test]
fn removing_a_library_leaves_its_files() {
    let fixture = fixture();
    fixture.write("Movies/Heat (1995)/heat.mkv", "x");
    let movies = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(movies);
    assert_eq!(fixture.titles(movies), ["Heat"]);
    while fixture.events.try_recv().is_ok() {}

    wait(fixture.app.remove_library(movies)).unwrap();
    assert_eq!(fixture.events.try_recv(), Ok(AppEvent::LibrariesChanged));
    assert_eq!(wait(fixture.app.movies(None)).unwrap(), []);
    assert!(fixture.path("Movies/Heat (1995)/heat.mkv").exists());
}

#[test]
fn api_keys_stay_out_of_the_database() {
    let fixture = fixture();
    wait(fixture.app.set_api_key(Provider::Tmdb, " secret-key-123 ".to_owned())).unwrap();
    assert!(wait(fixture.app.has_api_key(Provider::Tmdb)).unwrap());
    assert_eq!(fixture.secrets.0.lock().unwrap().values().collect::<Vec<_>>(), ["secret-key-123"]);
    for entry in fs::read_dir(fixture.path("data")).unwrap().map(|entry| entry.unwrap().path()) {
        let content = if entry.is_file() { fs::read(entry).unwrap() } else { Vec::new() };
        assert!(!content.windows(14).any(|part| part == b"secret-key-123"));
    }
    wait(fixture.app.set_api_key(Provider::Tmdb, " ".to_owned())).unwrap();
    assert!(!wait(fixture.app.has_api_key(Provider::Tmdb)).unwrap());
}

#[test]
fn settings_survive_a_restart_and_decide_about_missing_nfos() {
    let fixture = fixture();
    fixture.write("Movies/Heat (1995)/heat.mkv", "x");
    let movies = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(movies);
    assert!(fixture.movies(movies)[0].attention.contains(&AttentionFlag::MissingNfo));

    let mut settings = wait(fixture.app.settings()).unwrap();
    settings.default_profile.write_nfo = false;
    wait(fixture.app.save_settings(settings.clone())).unwrap();
    assert!(!fixture.movies(movies)[0].attention.contains(&AttentionFlag::MissingNfo));

    let common::Fixture { app, folder, secrets, .. } = fixture;
    drop(app);
    let (app, _events) =
        App::open_with_secrets(&folder.path().join("data"), &folder.path().join("config"), Box::new(secrets)).unwrap();
    assert_eq!(wait(app.settings()).unwrap(), settings);
}
