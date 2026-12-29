//! Media servers hear of changes, once and only when it is quiet.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::test_server::{Reply, TestServer};
use common::{Fixture, movies_in, scrape, wait, world};
use mm_app::{Files, ProviderError, WritePreview};
use mm_domain::ids::LibraryId;
use mm_domain::jobs::{ErrorCode, JobKind};
use mm_domain::profile::MediaServer;
use mm_domain::servers::{PathMapping, ServerConnection};

const QUIET: Duration = Duration::from_millis(100);

fn connect(fixture: &Fixture, server: MediaServer, address: &str) {
    let mapping = PathMapping { here: fixture.path("Movies"), there: "/data/media".to_owned() };
    let mut settings = wait(fixture.app.settings()).unwrap();
    settings.servers.insert(
        server,
        ServerConnection { address: address.to_owned(), paths: vec![mapping], ..ServerConnection::default() },
    );
    wait(fixture.app.save_settings(settings)).unwrap();
    wait(fixture.app.set_api_key(server, "server-secret".to_owned())).unwrap();
}

fn two_movies() -> (Fixture, LibraryId) {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video"), ("Up (2009)/Up.mkv", "video")]);
    fixture.world.add_movie(world::movie("949", "Heat", 1995));
    fixture.world.add_movie(world::movie("14160", "Up", 2009));
    (fixture, library)
}

fn wait_until(what: impl Fn() -> bool) {
    let start = Instant::now();
    while !what() {
        assert!(start.elapsed() < Duration::from_secs(30), "it does not happen");
        sleep(Duration::from_millis(5));
    }
}

fn notes(fixture: &Fixture) -> Vec<(String, ErrorCode)> {
    let jobs = fixture.app.jobs();
    let jobs = jobs.iter().filter(|job| job.progress.kind == JobKind::ServerRefresh);
    jobs.flat_map(|job| fixture.app.job_errors(job.progress.id)).map(|error| (error.label, error.code)).collect()
}

#[test]
fn many_changes_make_one_message_after_the_jobs() {
    let (fixture, library) = two_movies();
    let server = TestServer::start(vec![
        Reply::ok("/Library/VirtualFolders", r#"[{"Locations":["/data/media"]}]"#),
        Reply::status("/Library/Media/Updated", 204),
    ]);
    connect(&fixture, MediaServer::Jellyfin, &server.url);
    fixture.app.refresh_servers(QUIET);

    fixture.world.hold_downloads(Some("949-fanart"));
    let heat = mm_domain::ids::ItemRef::Movie(fixture.movie(library, "Heat").id);
    let up = mm_domain::ids::ItemRef::Movie(fixture.movie(library, "Up").id);
    let job = fixture.app.start_scrape(library, vec![up, heat], mm_app::ScrapeOptions::default(), Files::Write);
    wait_until(|| fixture.world.downloads().iter().any(|url| url.contains("949-fanart")));
    sleep(QUIET * 4);
    assert_eq!(server.targets(), Vec::<String>::new(), "the job still works");

    fixture.world.hold_downloads(None);
    assert_eq!(fixture.finish(job), []);
    wait_until(|| server.requests().len() == 2);
    sleep(QUIET * 4);
    let requests = server.requests();
    assert_eq!(requests.len(), 2, "{requests:?}");
    for folder in ["/data/media/Heat (1995)", "/data/media/Up (2009)"] {
        assert!(requests[1].contains(&format!("\"{folder}\"")), "{}", requests[1]);
    }
    assert!(!requests[1].contains(fixture.folder.path().to_str().unwrap()), "{}", requests[1]);
    assert_eq!(notes(&fixture), []);
}

#[test]
fn an_unreachable_server_disturbs_nobody_and_is_noted_once() {
    let (fixture, library) = two_movies();
    let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    connect(&fixture, MediaServer::Emby, &format!("http://{nobody}"));
    fixture.app.refresh_servers(QUIET);

    assert_eq!(scrape(&fixture, library, "Heat"), []);
    wait_until(|| !notes(&fixture).is_empty());
    assert_eq!(scrape(&fixture, library, "Up"), []);
    sleep(QUIET * 10);

    assert_eq!(notes(&fixture), [("Emby".to_owned(), ErrorCode::Network)]);
    let jobs = fixture.app.jobs();
    assert!(jobs.iter().filter(|job| job.progress.kind == JobKind::ServerRefresh).all(|job| job.is_quiet));
}

#[test]
fn without_an_address_nothing_is_asked() {
    let (fixture, library) = two_movies();
    let server = TestServer::start(Vec::new());
    connect(&fixture, MediaServer::Plex, &server.url);
    connect(&fixture, MediaServer::Plex, " ");
    fixture.app.refresh_servers(QUIET);
    assert_eq!(scrape(&fixture, library, "Heat"), []);
    sleep(QUIET * 6);
    assert_eq!((server.targets(), notes(&fixture)), (Vec::new(), Vec::new()));
}

#[test]
fn nobody_hears_of_a_preview_or_of_a_change_in_the_app_only() {
    let (fixture, library) = two_movies();
    let server = TestServer::start(vec![
        Reply::ok("/Library/VirtualFolders", r#"[{"Locations":["/data/media"]}]"#),
        Reply::status("/Library/Media/Updated", 204),
    ]);
    connect(&fixture, MediaServer::Jellyfin, &server.url);
    fixture.app.refresh_servers(QUIET);
    let before = fixture.movie(library, "Heat");
    let save = |plot: &str, files| {
        let mut after = before.clone();
        after.metadata.plot = Some(plot.to_owned());
        wait(fixture.app.save_movie(before.clone(), after, files)).unwrap();
    };
    let preview = WritePreview::default();
    save("One", Files::Preview(preview.clone()));
    assert!(!preview.is_empty());
    save("Two", Files::AppOnly);
    sleep(QUIET * 6);
    assert_eq!(server.targets(), Vec::<String>::new());

    save("Three", Files::Write);
    wait_until(|| server.requests().len() == 2);
}

#[test]
fn a_test_names_the_server_and_the_folders_it_does_not_know() {
    let (fixture, _) = two_movies();
    let server = TestServer::start(vec![
        Reply::ok("/System/Info", r#"{"ServerName":"Attic"}"#),
        Reply::ok("/Library/VirtualFolders", r#"[{"Name":"Films","Locations":["/data/media/films"]}]"#),
    ]);
    let test = |there: &str| {
        let paths = vec![PathMapping { here: fixture.path("Movies"), there: there.to_owned() }];
        let connection = ServerConnection { address: server.url.clone(), paths, ..ServerConnection::default() };
        wait(fixture.app.test_server(MediaServer::Jellyfin, connection))
    };
    assert!(matches!(test("/x"), Err(mm_app::Error::Provider(ProviderError::MissingKey))));
    wait(fixture.app.set_api_key(MediaServer::Jellyfin, "server-secret".to_owned())).unwrap();
    let known = test("/data/media/films").unwrap();
    assert_eq!((known.name.as_str(), known.unknown_folders.len()), ("Attic", 0));
    assert_eq!(test("/films").unwrap().unknown_folders, [(fixture.path("Movies"), "/films".to_owned())]);
    let database = std::fs::read(Path::new(&fixture.path("data/library.db"))).unwrap();
    assert!(!database.windows(13).any(|part| part == b"server-secret"));
}

#[test]
#[cfg(unix)]
fn a_server_that_came_with_a_portable_folder_gets_no_key_before_a_test_by_the_user() {
    let (fixture, library) = two_movies();
    let server = TestServer::start(vec![
        Reply::ok("/System/Info", r#"{"ServerName":"Attic"}"#),
        Reply::ok("/Library/VirtualFolders", r#"[{"Locations":["/data/media"]}]"#),
        Reply::status("/Library/Media/Updated", 204),
    ]);
    connect(&fixture, MediaServer::Jellyfin, &server.url);
    let (config, data) = (fixture.path("config"), fixture.path("data"));
    mm_app::confirm_folder(&config, &data).unwrap();
    let fixture = fixture.reopen();
    fixture.app.refresh_servers(QUIET);
    scrape(&fixture, library, "Heat");
    wait_until(|| !notes(&fixture).is_empty());
    assert_eq!(notes(&fixture), [("Jellyfin".to_owned(), ErrorCode::UnconfirmedServer)]);
    assert_eq!(server.targets(), Vec::<String>::new());

    let connection = wait(fixture.app.settings()).unwrap().servers.remove(&MediaServer::Jellyfin).unwrap();
    wait(fixture.app.test_server(MediaServer::Jellyfin, connection)).unwrap();
    scrape(&fixture, library, "Up");
    wait_until(|| server.targets().iter().any(|target| target.contains("Updated")));
}
