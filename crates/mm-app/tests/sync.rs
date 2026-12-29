//! Trakt and Kodi know more, or less, than the library.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::test_server::{Reply, TestServer};
use common::{Fixture, fixture, movies_in, wait};
use mm_app::{
    AppEvent, Error, LoginState, NotFound, ProviderError, Secret, StopComparing, SyncCounts, SyncPlan, WhyNotFound,
};
use mm_domain::ids::{LibraryId, Timestamp};
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_domain::metadata::Provider;
use mm_domain::profile::MediaServer;
use mm_domain::servers::{ServerConnection, ServerUser, SyncDirection};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

const FAR: i64 = 99_999_999_999;
const HISTORY: &str =
    r#"[{"plays":2,"last_watched_at":"2026-02-27T22:17:00.000Z","movie":{"ids":{"trakt":1,"tmdb":14160}}}]"#;

/// Heat was watched and rated here; Trakt knows that Up was watched, and a rating for it.
fn library() -> (Fixture, LibraryId) {
    let nfo = |title: &str, id: &str, more: &str| {
        format!("<movie><title>{title}</title><uniqueid type=\"tmdb\" default=\"true\">{id}</uniqueid>{more}</movie>")
    };
    let heat = nfo("Heat", "949", "<watched>true</watched><playcount>1</playcount><userrating>9</userrating>");
    let (fixture, library) = movies_in(&[
        ("Heat (1995)/Heat.mkv", "video"),
        ("Heat (1995)/movie.nfo", &heat),
        ("Up (2009)/Up.mkv", "video"),
        ("Up (2009)/movie.nfo", &nfo("Up", "14160", "")),
    ]);
    fixture.secrets.0.lock().unwrap().insert("api-key-trakt".to_owned(), "app-id app-secret".to_owned());
    (fixture, library)
}

fn log_in(fixture: &Fixture, expires: i64) {
    fixture.secrets.0.lock().unwrap().insert("trakt-login".to_owned(), format!("{expires} access-1 refresh-1"));
}

fn direct(fixture: &Fixture, direction: SyncDirection) {
    let mut settings = wait(fixture.app.settings()).unwrap();
    settings.trakt_direction = direction;
    wait(fixture.app.save_settings(settings)).unwrap();
}

fn trakt(first: Vec<Reply>) -> TestServer {
    let rating =
        r#"[{"rated_at":"2026-01-01T00:00:00.000Z","rating":8,"type":"movie","movie":{"ids":{"tmdb":14160}}}]"#;
    let added = r#"{"added":{},"not_found":{"movies":[]}}"#;
    let mut replies = first;
    replies.extend([
        Reply::ok("/sync/watched/movies", HISTORY),
        Reply::ok("/sync/watched/", "[]"),
        Reply::ok("/sync/ratings/movies", rating),
        Reply::ok("/sync/ratings/", "[]"),
        Reply::ok("/sync/collection/", "[]"),
        Reply::ok("/sync/ratings", added).with_status(201),
        Reply::ok("/sync/history", added).with_status(201),
        Reply::status("/sync/collection", 420),
        Reply::ok("/oauth/token", r#"{"access_token":"access-2","refresh_token":"refresh-2","expires_in":604800}"#),
    ]);
    TestServer::start(replies)
}

#[test]
fn a_sync_adds_on_both_sides_and_removes_nothing() {
    let log = Log::default();
    tracing::subscriber::set_global_default(log.clone()).unwrap();
    let (fixture, library) = library();
    let server = trakt(Vec::new());
    fixture.world.set_trakt(&server.url);
    log_in(&fixture, FAR);
    direct(&fixture, SyncDirection::Both);

    let plan = wait(fixture.app.plan_trakt_sync()).unwrap();
    let expected = SyncCounts {
        watched_here: 1,
        rated_here: 1,
        watched_there: 1,
        rated_there: 1,
        collected_there: 2,
        ..SyncCounts::default()
    };
    assert_eq!(plan.counts(), expected);
    assert!(server.requests().iter().all(|request| !request.starts_with("POST")), "a plan changes nothing");
    assert!(!fixture.movie(library, "Up").user.watched);

    // The collection of the account is full; the rest arrives.
    let errors = fixture.finish(fixture.app.start_sync(plan).unwrap());
    assert_eq!(errors, [("Trakt".to_owned(), ErrorCode::AccountLimit)]);
    let up = fixture.movie(library, "Up").user;
    assert_eq!((up.watched, up.play_count, up.rating), (true, 2, Some(8.)));
    assert!(fixture.movie(library, "Heat").user.watched);
    let sent: Vec<_> = server.requests().into_iter().filter(|request| request.starts_with("POST")).collect();
    let targets: Vec<_> = sent.iter().map(|request| request.split(' ').nth(1).unwrap()).collect();
    assert_eq!(targets, ["/sync/history", "/sync/ratings", "/sync/collection"]);
    assert!(sent[0].contains("949") && !sent[0].contains("14160"), "{}", sent[0]);
    assert!(server.requests().iter().all(|request| !request.contains("remove") && !request.starts_with("DELETE")));
    assert!(!fixture.read("Movies/Up (2009)/movie.nfo").contains("watched"), "only the database");

    // And no secret is left behind.
    let database = std::fs::read(fixture.path("data/library.db")).unwrap();
    let texts = [String::from_utf8_lossy(&database).into_owned(), log.0.lock().unwrap().clone()];
    for secret in ["app-id", "app-secret", "access-1", "refresh-1"] {
        assert!(texts.iter().all(|text| !text.contains(secret)), "{secret} is there");
    }
    assert!(!texts[1].is_empty(), "nothing was logged at all");
}

#[test]
fn a_token_is_renewed_once_and_kept() {
    let (fixture, _) = library();
    let server = trakt(Vec::new());
    fixture.world.set_trakt(&server.url);
    log_in(&fixture, 1);
    wait(fixture.app.plan_trakt_sync()).unwrap();
    let renewals = |server: &TestServer| server.requests().iter().filter(|r| r.contains("/oauth/token")).count();
    assert_eq!(renewals(&server), 1);
    assert!(server.requests()[0].contains("refresh-1"));
    assert!(server.requests()[1..].iter().all(|request| request.contains("Bearer access-2")));
    assert!(fixture.secrets.0.lock().unwrap()["trakt-login"].ends_with("access-2 refresh-2"));

    // Refused before its time.
    let server = trakt(vec![Reply::status("/sync/watched/movies", 401)]);
    fixture.world.set_trakt(&server.url);
    log_in(&fixture, FAR);
    wait(fixture.app.plan_trakt_sync()).unwrap();
    assert_eq!(renewals(&server), 1);
}

#[test]
fn a_login_that_ended_is_forgotten_but_not_one_that_cannot_be_renewed_now() {
    let (fixture, _) = library();
    let plan = |code: u16| {
        let server = TestServer::start(vec![Reply::status("/oauth/token", code)]);
        fixture.world.set_trakt(&server.url);
        log_in(&fixture, 1);
        let error = wait(fixture.app.plan_trakt_sync()).unwrap_err();
        assert!(matches!(error, Error::Provider(_)), "{error}");
        wait(fixture.app.is_logged_in_at_trakt()).unwrap()
    };
    assert!(!plan(401));
    assert!(plan(503));
    wait(fixture.app.leave_trakt()).unwrap();
    let error = wait(fixture.app.plan_trakt_sync()).unwrap_err();
    assert!(matches!(error, Error::Provider(ProviderError::MissingKey)));
}

#[test]
fn a_login_is_stored_when_the_user_confirms_and_ends_with_the_app_key() {
    let (fixture, _) = library();
    let server = TestServer::start(vec![
        Reply::ok(
            "/oauth/device/code",
            r#"{"device_code":"d","user_code":"AB12","verification_url":"https://trakt.tv/activate","expires_in":600,"interval":5}"#,
        ),
        Reply::status("/oauth/device/token", 400),
        Reply::ok("/oauth/device/token", r#"{"access_token":"a","refresh_token":"r","expires_in":604800}"#),
    ]);
    fixture.world.set_trakt(&server.url);
    let code = wait(fixture.app.trakt_code()).unwrap();
    assert_eq!(wait(fixture.app.try_trakt_login(code.clone())).unwrap(), LoginState::Waiting);
    assert!(!wait(fixture.app.is_logged_in_at_trakt()).unwrap());
    assert_eq!(wait(fixture.app.try_trakt_login(code)).unwrap(), LoginState::Done);
    assert!(wait(fixture.app.is_logged_in_at_trakt()).unwrap());
    wait(fixture.app.set_api_key(Provider::Trakt, "another-app".to_owned())).unwrap();
    assert!(!wait(fixture.app.is_logged_in_at_trakt()).unwrap());
}

#[test]
fn kodi_tells_what_was_watched() {
    let (fixture, library) = library();
    let answer = r#"{"id":1,"jsonrpc":"2.0","result":{"limits":{"start":0,"end":1,"total":1},"movies":[{"movieid":1,"label":"Up","playcount":1,"lastplayed":"2026-01-02 20:00:00","uniqueid":{"tmdb":"14160"}}],"tvshows":[],"episodes":[]}}"#;
    let server = TestServer::start(vec![Reply::ok("/jsonrpc", answer)]);
    let mut settings = wait(fixture.app.settings()).unwrap();
    let connection = ServerConnection { address: server.url.clone(), ..ServerConnection::default() };
    settings.servers.insert(MediaServer::Kodi, connection);
    wait(fixture.app.save_settings(settings)).unwrap();
    let plan = wait(fixture.app.plan_kodi_import()).unwrap();
    assert_eq!(plan.counts(), SyncCounts { watched_here: 1, ..SyncCounts::default() });
    assert_eq!(fixture.finish(fixture.app.start_sync(plan).unwrap()), []);
    assert!(fixture.movie(library, "Up").user.watched);
    assert!(wait(fixture.app.plan_kodi_import()).unwrap().is_empty());
}

/// Dark, with a first episode by its own id and a second one by its number, and a third that is not at the server.
fn with_series() -> (Fixture, LibraryId, LibraryId) {
    let (fixture, movies) = library();
    let show = r#"<tvshow><title>Dark</title><uniqueid type="tvdb" default="true">7</uniqueid></tvshow>"#;
    fixture.write("Series/Dark/tvshow.nfo", show);
    for (number, id) in [(1, r#"<uniqueid type="tvdb" default="true">71</uniqueid>"#), (2, ""), (3, "")] {
        let name = format!("Series/Dark/Season 01/Dark.S01E0{number}");
        fixture.write(&format!("{name}.mkv"), &format!("video {number}"));
        let nfo = format!(
            "<episodedetails><title>Part {number}</title><season>1</season><episode>{number}</episode>{id}</episodedetails>"
        );
        fixture.write(&format!("{name}.nfo"), &nfo);
    }
    let series = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(series);
    wait(fixture.app.set_api_key(Secret::Server(MediaServer::Jellyfin), "server-key".to_owned())).unwrap();
    (fixture, movies, series)
}

fn as_user(server: &TestServer, id: &str) -> ServerConnection {
    let user = Some(ServerUser { id: id.to_owned(), name: "Somebody".to_owned() });
    ServerConnection { address: server.url.clone(), user, ..ServerConnection::default() }
}

fn plan(fixture: &Fixture, connection: ServerConnection) -> mm_app::Result<SyncPlan> {
    wait(fixture.app.plan_server_import(MediaServer::Jellyfin, connection, StopComparing::default()))
}

fn missing(title: &str) -> NotFound {
    NotFound { title: title.to_owned(), why: WhyNotFound::Missing }
}

const USERS: &str = r#"[{"Id":"anna","Name":"Anna"},{"Id":"ben","Name":"Ben"}]"#;

/// Anna has watched Up, Alien, which is not in the library, and two episodes; Ben nothing.
fn jellyfin(first: Vec<Reply>) -> TestServer {
    let movie = |name: &str, tmdb: &str| {
        format!(
            r#"{{"Id":"{tmdb}","Name":"{name}","ProviderIds":{{"Tmdb":"{tmdb}"}},"UserData":{{"Played":true,"PlayCount":2,"LastPlayedDate":"2026-02-27T22:17:00.0000000Z"}}}}"#
        )
    };
    let episode = |number: u32, ids: &str| {
        format!(
            r#"{{"Id":"e{number}","SeriesId":"s","SeriesName":"Dark","ParentIndexNumber":1,"IndexNumber":{number},"ProviderIds":{ids},"UserData":{{"Played":true,"PlayCount":1}}}}"#
        )
    };
    let list = |items: &[String]| format!(r#"{{"Items":[{}],"TotalRecordCount":{}}}"#, items.join(","), items.len());
    let two = |items: String| format!(r#"{{"Items":[{items}],"TotalRecordCount":2}}"#);
    let mut replies = first;
    replies.extend([
        Reply::ok("/Users", USERS),
        Reply::ok("/Items?UserId=anna&IncludeItemTypes=Movie", &two(movie("Up", "14160"))),
        Reply::ok("/Items?UserId=anna&IncludeItemTypes=Movie", &two(movie("Alien", "348"))),
        // The first one has another number there.
        Reply::ok(
            "/Items?UserId=anna&IncludeItemTypes=Episode",
            &list(&[episode(9, r#"{"Tvdb":"71"}"#), episode(2, "{}")]),
        ),
        Reply::ok(
            "/Items?UserId=anna&IncludeItemTypes=Series",
            &list(&[r#"{"Id":"s","ProviderIds":{"Tvdb":"7"}}"#.to_owned()]),
        ),
        Reply::ok("/Items?UserId=ben", &list(&[])),
    ]);
    TestServer::start(replies)
}

#[test]
fn a_media_server_tells_what_one_of_its_users_has_watched() {
    let (fixture, movies, series) = with_series();
    // Locks are about metadata; the watched state is the user's own.
    let mut up = fixture.movie(movies, "Up");
    up.locked.all = true;
    fixture.store().save_movies(&[up]).unwrap();
    let nfo = fixture.read("Movies/Up (2009)/movie.nfo");
    let server = jellyfin(Vec::new());
    let users = wait(fixture.app.server_users(MediaServer::Jellyfin, as_user(&server, ""))).unwrap();
    assert_eq!(users.iter().map(|user| user.name.as_str()).collect::<Vec<_>>(), ["Anna", "Ben"]);

    assert!(plan(&fixture, as_user(&server, "ben")).unwrap().is_empty(), "nothing is taken from Anna");
    let found = plan(&fixture, as_user(&server, "anna")).unwrap();
    assert_eq!(found.counts(), SyncCounts { watched_here: 3, ..SyncCounts::default() });
    assert_eq!(found.not_found(), [missing("Alien")]);
    assert!(!fixture.movie(movies, "Up").user.watched, "a plan changes nothing");

    assert_eq!(fixture.finish(fixture.app.start_sync(found).unwrap()), []);
    let up = fixture.movie(movies, "Up").user;
    assert_eq!((up.watched, up.play_count, up.last_played), (true, 2, Some(Timestamp(1_772_230_620))));
    assert!(fixture.movie(movies, "Heat").user.watched, "only watched here, and it stays");
    let show = wait(fixture.app.shows(Some(series))).unwrap()[0].id;
    let episodes = fixture.store().episodes(show).unwrap();
    let mut watched: Vec<_> =
        episodes.iter().map(|episode| (episode.numbers.aired.unwrap().episode, episode.user.watched)).collect();
    watched.sort_unstable();
    assert_eq!(watched, [(1, true), (2, true), (3, false)]);
    assert_eq!(fixture.read("Movies/Up (2009)/movie.nfo"), nfo, "only the database");

    let again = plan(&fixture, as_user(&jellyfin(Vec::new()), "anna")).unwrap();
    assert!(again.is_empty());
    assert_eq!(again.not_found(), [missing("Alien")]);
    let targets = server.targets();
    assert!(targets.iter().all(|target| target.starts_with('/') && !target.contains("server-key")), "{targets:?}");
}

#[test]
fn a_user_that_is_gone_has_to_be_chosen_again() {
    let (fixture, ..) = with_series();
    let server = jellyfin(Vec::new());
    let nobody = ServerConnection { user: None, ..as_user(&server, "") };
    for connection in [as_user(&server, "gone"), nobody] {
        assert!(matches!(plan(&fixture, connection), Err(Error::NoServerUser)));
    }
    assert_eq!(targets(&server, "/Items"), 0);
}

#[test]
fn an_import_takes_everything_or_nothing() {
    let (fixture, movies, _) = with_series();
    // Away in the middle, after the movies.
    let server = jellyfin(vec![Reply::status("/Items?UserId=anna&IncludeItemTypes=Episode", 503)]);
    let error = plan(&fixture, as_user(&server, "anna")).unwrap_err();
    assert!(matches!(error, Error::Provider(ProviderError::Unavailable)), "{error}");
    let server = TestServer::start(vec![Reply::status("/Users", 401)]);
    let error = plan(&fixture, as_user(&server, "anna")).unwrap_err();
    assert!(matches!(error, Error::Provider(ProviderError::RejectedKey)), "{error}");
    let off = ServerConnection { address: "http://127.0.0.1:9".to_owned(), ..as_user(&server, "anna") };
    let error = plan(&fixture, off).unwrap_err();
    assert!(matches!(error, Error::Provider(ProviderError::Offline)), "{error}");

    let slow = "/Items?UserId=anna&IncludeItemTypes=Movie";
    let server = jellyfin(vec![Reply::ok(slow, "").after(Duration::from_secs(20))]);
    let stop = StopComparing::default();
    let started = std::time::Instant::now();
    let reply = fixture.app.plan_server_import(MediaServer::Jellyfin, as_user(&server, "anna"), stop.clone());
    while targets(&server, slow) == 0 {
        std::thread::sleep(Duration::from_millis(1));
    }
    stop.stop();
    assert!(matches!(wait(reply), Err(Error::Stopped)));
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(!fixture.movie(movies, "Up").user.watched);
}

/// A file here has the third and the fifth episode; the server only knows that it goes from the third to the fifth.
#[test]
fn an_episode_between_those_of_a_file_is_not_watched_with_them() {
    let (fixture, _, series) = with_series();
    let dark = wait(fixture.app.shows(Some(series))).unwrap()[0].id;
    let nfo = |number: u32| format!("<episodedetails><season>2</season><episode>{number}</episode></episodedetails>");
    fixture.write("Series/Dark/Season 02/Dark.S02E03E05.mkv", "video of two");
    fixture.write("Series/Dark/Season 02/Dark.S02E03E05.nfo", &(nfo(3) + &nfo(5)));
    fixture.write("Series/Dark/Season 02/Dark.S02E04.mkv", "video of one");
    fixture.scan(series);
    let item = r#"{"Id":"e","SeriesId":"s","SeriesName":"Dark","ParentIndexNumber":2,"IndexNumber":3,"IndexNumberEnd":5,"UserData":{"Played":true}}"#;
    let list = |item: &str| format!(r#"{{"Items":[{item}],"TotalRecordCount":1}}"#);
    let server = TestServer::start(vec![
        Reply::ok("/Users", USERS),
        Reply::ok("/Items?UserId=anna&IncludeItemTypes=Movie", r#"{"Items":[],"TotalRecordCount":0}"#),
        Reply::ok("/Items?UserId=anna&IncludeItemTypes=Episode", &list(item)),
        Reply::ok("/Items?UserId=anna&IncludeItemTypes=Series", &list(r#"{"Id":"s","ProviderIds":{"Tvdb":"7"}}"#)),
    ]);
    let found = plan(&fixture, as_user(&server, "anna")).unwrap();
    let unsure = NotFound { title: "Dark S02E04".to_owned(), why: WhyNotFound::UnsureNumber };
    assert_eq!(found.not_found(), [unsure]);
    fixture.finish(fixture.app.start_sync(found).unwrap());
    let episodes = fixture.store().episodes(dark).unwrap();
    let mut watched: Vec<_> = episodes.iter().filter(|episode| episode.user.watched).collect();
    watched.sort_by_key(|episode| episode.numbers.aired);
    assert_eq!(watched.iter().map(|episode| episode.numbers.aired.unwrap().episode).collect::<Vec<_>>(), [3, 5]);
}

#[test]
fn a_cancelled_import_tells_of_what_it_has_done() {
    let (fixture, library) = library();
    let count = 5_000;
    let up = fixture.movie(library, "Up");
    let one = |number: usize| {
        let mut movie = up.clone();
        movie.id = mm_domain::ids::MovieId::NEW;
        movie.files.clear();
        movie.metadata.ids[0].value = format!("9{number}");
        movie
    };
    let first = fixture.store().save_movies(&(0..count).map(one).collect::<Vec<_>>()).unwrap()[0];
    let watched: Vec<_> = (0..count)
        .map(|number| {
            format!(r#"{{"movieid":{number},"playcount":1,"lastplayed":"","uniqueid":{{"tmdb":"9{number}"}}}}"#)
        })
        .collect();
    let answer = format!(
        r#"{{"id":1,"jsonrpc":"2.0","result":{{"movies":[{}],"tvshows":[],"episodes":[]}}}}"#,
        watched.join(",")
    );
    let server = TestServer::start(vec![Reply::ok("/jsonrpc", &answer)]);
    let connection = ServerConnection { address: server.url.clone(), ..ServerConnection::default() };
    fixture.change_all_settings(|settings| drop(settings.servers.insert(MediaServer::Kodi, connection)));
    let plan = wait(fixture.app.plan_kodi_import()).unwrap();
    assert_eq!(plan.counts().watched_here, count);

    while fixture.events.try_recv().is_ok() {}
    let store = fixture.store();
    let job = fixture.app.start_sync(plan).unwrap();
    while !store.movie(first).unwrap().unwrap().user.watched {}
    fixture.app.cancel_job(job);
    fixture.finish(job);
    assert!(
        std::iter::from_fn(|| fixture.events.try_recv().ok()).any(|event| event == AppEvent::ItemsChanged(library))
    );
}

fn targets(server: &TestServer, start: &str) -> usize {
    server.targets().iter().filter(|target| target.starts_with(start)).count()
}

fn rating_of(title: &str, rating: u8, at: &str) -> Reply {
    let id = if title == "Heat" { 949 } else { 14160 };
    let body = format!(r#"[{{"rated_at":"{at}","rating":{rating},"movie":{{"ids":{{"tmdb":{id}}}}}}}]"#);
    Reply::ok("/sync/ratings/movies", &body)
}

fn rate(fixture: &Fixture, library: LibraryId, title: &str, rating: f32) {
    let mut movie = fixture.movie(library, title);
    movie.user.rating = Some(rating);
    fixture.store().save_movies(&[movie]).unwrap();
}

#[test]
fn a_watched_special_is_sent_only_once() {
    let fixture = fixture();
    fixture.secrets.0.lock().unwrap().insert("api-key-trakt".to_owned(), "app-id".to_owned());
    log_in(&fixture, FAR);
    direct(&fixture, SyncDirection::ToTrakt);
    let show = r#"<tvshow><title>Dark</title><uniqueid type="tvdb" default="true">7</uniqueid></tvshow>"#;
    fixture.write("Series/Dark/tvshow.nfo", show);
    fixture.write("Series/Dark/Specials/Dark.S00E01.mkv", "video");
    let episode = "<episodedetails><title>Extra</title><season>0</season><episode>1</episode><watched>true</watched><playcount>1</playcount></episodedetails>";
    fixture.write("Series/Dark/Specials/Dark.S00E01.nfo", episode);
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let server = trakt(vec![Reply::ok("/sync/watched/movies", "[]")]);
    fixture.world.set_trakt(&server.url);
    let plan = wait(fixture.app.plan_trakt_sync()).unwrap();
    assert_eq!(plan.counts().watched_there, 1);

    // What Trakt says then: without being asked for specials it keeps quiet about them.
    let special = r#"[{"show":{"ids":{"tvdb":7}},"seasons":[{"number":0,"episodes":[{"number":1,"plays":1}]}]}]"#;
    let server = trakt(vec![
        Reply::ok("/sync/watched/shows?extended=progress&specials=true", special),
        Reply::ok("/sync/watched/shows", r#"[{"show":{"ids":{"tvdb":7}},"seasons":[]}]"#),
    ]);
    fixture.world.set_trakt(&server.url);
    assert_eq!(wait(fixture.app.plan_trakt_sync()).unwrap().counts().watched_there, 0);
}

#[test]
fn a_comparison_from_before_another_sync_is_not_used() {
    let (fixture, _) = library();
    let server = trakt(Vec::new());
    fixture.world.set_trakt(&server.url);
    log_in(&fixture, FAR);
    direct(&fixture, SyncDirection::ToTrakt);
    let [first, second] = [0, 1].map(|_| wait(fixture.app.plan_trakt_sync()).unwrap());
    let job = fixture.app.start_sync(first).unwrap();
    assert!(matches!(wait(fixture.app.plan_trakt_sync()), Err(Error::OtherSync)));
    assert!(matches!(fixture.app.start_sync(second), Err(Error::OtherSync)));
    fixture.finish(job);
    assert_eq!(targets(&server, "POST /sync/history"), 1);
}

#[test]
fn a_rating_changed_since_the_comparison_stays() {
    let (fixture, library) = library();
    rate(&fixture, library, "Up", 4.);
    let server = trakt(vec![rating_of("Up", 8, "2099-01-01T00:00:00.000Z")]);
    fixture.world.set_trakt(&server.url);
    log_in(&fixture, FAR);
    let plan = wait(fixture.app.plan_trakt_sync()).unwrap();
    assert_eq!(plan.counts().replaced_here, 1);
    rate(&fixture, library, "Up", 6.);
    let errors = fixture.finish(fixture.app.start_sync(plan).unwrap());
    assert_eq!(errors, [("Up".to_owned(), ErrorCode::ChangedMeanwhile)]);
    let up = fixture.movie(library, "Up").user;
    assert_eq!((up.rating, up.watched), (Some(6.), true));
}

#[test]
fn a_rating_of_unknown_age_is_kept() {
    let (fixture, library) = library();
    for direction in [SyncDirection::FromTrakt, SyncDirection::ToTrakt, SyncDirection::Both] {
        let server = trakt(vec![rating_of("Heat", 5, "2026-01-01T00:00:00.000Z")]);
        fixture.world.set_trakt(&server.url);
        log_in(&fixture, FAR);
        direct(&fixture, direction);
        let plan = wait(fixture.app.plan_trakt_sync()).unwrap();
        fixture.finish(fixture.app.start_sync(plan).unwrap());
        assert_eq!(fixture.movie(library, "Heat").user.rating, Some(9.));
        assert_eq!(targets(&server, "POST /sync/ratings"), 0);
    }
}

#[test]
fn a_login_that_is_being_renewed_can_be_ended() {
    let (fixture, _) = library();
    let tokens = r#"{"access_token":"access-2","refresh_token":"refresh-2","expires_in":604800}"#;
    let server = trakt(vec![Reply::ok("/oauth/token", tokens).after(Duration::from_millis(500))]);
    fixture.world.set_trakt(&server.url);
    log_in(&fixture, 1);
    let plan = fixture.app.plan_trakt_sync();
    while targets(&server, "POST /oauth/token") == 0 {
        std::thread::sleep(Duration::from_millis(1));
    }
    wait(fixture.app.leave_trakt()).unwrap();
    let _ = wait(plan);
    assert!(!wait(fixture.app.is_logged_in_at_trakt()).unwrap());
}

#[test]
fn a_cancelled_login_stores_nothing_even_when_the_answer_is_on_its_way() {
    let (fixture, _) = library();
    let server = TestServer::start(vec![
        Reply::ok(
            "/oauth/device/code",
            r#"{"device_code":"d","user_code":"AB12","verification_url":"https://trakt.tv/activate","expires_in":600,"interval":5}"#,
        ),
        Reply::ok("/oauth/device/token", r#"{"access_token":"a","refresh_token":"r","expires_in":604800}"#)
            .after(Duration::from_millis(300)),
        Reply::ok("/oauth/revoke", ""),
    ]);
    fixture.world.set_trakt(&server.url);
    let code = wait(fixture.app.trakt_code()).unwrap();
    let attempt = fixture.app.try_trakt_login(code);
    while targets(&server, "POST /oauth/device/token") == 0 {
        std::thread::sleep(Duration::from_millis(1));
    }
    wait(fixture.app.cancel_trakt_login()).unwrap();
    assert_eq!(wait(attempt).unwrap(), LoginState::Ended);
    assert!(!wait(fixture.app.is_logged_in_at_trakt()).unwrap());
    assert_eq!(targets(&server, "POST /oauth/revoke"), 1);
}

/// Everything that is logged, at any level.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<String>>);

impl Subscriber for Log {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, attributes: &Attributes<'_>) -> Id {
        attributes.record(&mut Text(&mut self.0.lock().unwrap()));
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, values: &Record<'_>) {
        values.record(&mut Text(&mut self.0.lock().unwrap()));
    }

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        event.record(&mut Text(&mut self.0.lock().unwrap()));
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

struct Text<'a>(&'a mut String);

impl Visit for Text<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = writeln!(self.0, "{field}={value:?}");
    }
}
