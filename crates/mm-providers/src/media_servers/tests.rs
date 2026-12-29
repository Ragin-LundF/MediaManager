use std::sync::{Arc, Mutex};

use mm_domain::ids::Timestamp;
use mm_domain::metadata::Provider;
use mm_domain::tv::EpisodeNumber;
use serde_json::{Value, json};

use super::*;
use crate::entry::{EntryKind, PlayedEpisode};
use crate::test_support::{Reply, TestServer, id};

fn client(server: MediaServer, at: &TestServer, secret: &str) -> MediaServerClient {
    MediaServerClient::new(server, &at.url, Some(secret)).unwrap()
}

fn folders(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

fn body(request: &str) -> Value {
    serde_json::from_str(request.lines().last().unwrap()).unwrap()
}

#[test]
fn addresses_are_checked_before_a_secret_goes_there() {
    assert_eq!(server_address(" nas:8096 ").unwrap(), "http://nas:8096");
    assert_eq!(server_address("https://nas.test/jellyfin/").unwrap(), "https://nas.test/jellyfin");
    for bad in ["", "http://", "file:///etc", "http://me:secret@nas:8096", "http://nas/?api_key=1"] {
        assert_eq!(server_address(bad), Err(ProviderError::InvalidAddress), "{bad}");
    }
}

#[test]
fn folders_are_the_same_in_either_spelling() {
    assert!(
        contains_folder("/data/U\u{308}ber", "/data/\u{dc}ber/Up")
            && contains_folder("/data/\u{dc}ber", "/data/U\u{308}ber")
    );
    assert!(contains_folder(r"D:\Media\", r"d:\media\Up") && contains_folder("D:/Media", r"d:\MEDIA"));
    assert!(contains_folder("/", "/data") && contains_folder("smb://nas/Media", "smb://nas/Media/Up"));
    assert!(!contains_folder("/data/Up", "/data/up") && !contains_folder("/data/Up", "/data/Up 2"));
}

#[tokio::test]
async fn jellyfin_and_emby_get_all_folders_in_one_request() {
    let headers = [
        (MediaServer::Jellyfin, "authorization: MediaBrowser Token=\"key\""),
        (MediaServer::Emby, "x-emby-token: key"),
    ];
    for (kind, header) in headers {
        let server = TestServer::start(vec![
            Reply::ok("/Library/VirtualFolders", r#"[{"Locations":["/data"]}]"#),
            Reply::status("/Library/Media/Updated", 204),
        ]);
        let client = client(kind, &server, "key");
        // "ü" of two characters, as macOS gives it.
        client.refresh(&folders(&["/data/U\u{308}ber", "/data/Up"])).await.unwrap();
        let requests = server.requests();
        assert_eq!(requests.len(), 2);
        assert!(requests.iter().all(|request| request.contains(header)), "{requests:?}");
        let update = |path: &str| json!({ "Path": path, "UpdateType": "Modified" });
        assert_eq!(body(&requests[1]), json!({ "Updates": [update("/data/\u{dc}ber"), update("/data/Up")] }));
    }
}

#[tokio::test]
async fn very_many_folders_become_one_look_at_everything() {
    let server = TestServer::start(vec![Reply::status("/Library/Refresh", 204)]);
    let many: Vec<String> = (0..=MOST_FOLDERS).map(|number| format!("/data/{number}")).collect();
    client(MediaServer::Jellyfin, &server, "key").refresh(&many).await.unwrap();
    assert_eq!(server.targets(), ["POST /Library/Refresh HTTP/1.1"]);
}

#[tokio::test]
async fn plex_scans_a_folder_in_the_library_it_belongs_to() {
    let sections = r#"{"MediaContainer":{"Directory":[
        {"key":"1","Location":[{"id":1,"path":"/data/Movies"}]},{"key":"2","Location":[{"id":2,"path":"/data/Shows"}]}]}}"#;
    let server = TestServer::start(vec![
        Reply::ok("/library/sections/1/refresh", ""),
        Reply::ok("/library/sections", &sections.replace('\n', "")),
    ]);
    let changed = folders(&["/data/Movies/Up & Away", "/data/Movies 2/Up", "/other"]);
    client(MediaServer::Plex, &server, "token").refresh(&changed).await.unwrap();
    let targets = server.targets();
    assert_eq!(targets.len(), 2, "{targets:?}");
    assert!(targets[1].starts_with("/library/sections/1/refresh?path=%2Fdata%2FMovies%2FUp+%26+Away "), "{targets:?}");
    assert!(targets.iter().all(|target| !target.contains("token")), "the token is in no address");
    assert!(server.requests()[1].contains("x-plex-token: token"));
}

const PLEX_SECTIONS: &str = r#"{"MediaContainer":{"Directory":[{"key":"1","Location":[{"path":"/data/Movies"}]},{"key":"2","Location":[{"path":"/data/Shows"}]}]}}"#;

#[tokio::test]
async fn a_change_above_the_libraries_of_a_server_reaches_them() {
    let plex = TestServer::start(vec![
        Reply::ok("/library/sections/1/refresh", ""),
        Reply::ok("/library/sections/2/refresh", ""),
        Reply::ok("/library/sections", PLEX_SECTIONS),
    ]);
    client(MediaServer::Plex, &plex, "token").refresh(&folders(&["/data"])).await.unwrap();
    let targets = plex.targets();
    assert!(targets[1].starts_with("/library/sections/1/refresh?path=%2Fdata%2FMovies "), "{targets:?}");
    assert!(targets[2].starts_with("/library/sections/2/refresh?path=%2Fdata%2FShows "), "{targets:?}");

    let emby = TestServer::start(vec![
        Reply::ok("/Library/VirtualFolders", r#"[{"Locations":["/data/Movies","/data/Shows"]}]"#),
        Reply::status("/Library/Media/Updated", 204),
    ]);
    client(MediaServer::Emby, &emby, "key").refresh(&folders(&["/data", "/data/Shows/Dark"])).await.unwrap();
    let paths: Vec<_> = body(emby.requests().last().unwrap())["Updates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|update| update["Path"].clone())
        .collect();
    assert_eq!(paths, ["/data/Movies", "/data/Shows", "/data/Shows/Dark"]);
}

#[tokio::test]
async fn a_server_that_knows_none_of_the_folders_is_no_success() {
    for (kind, target, answer) in [
        (MediaServer::Plex, "/library/sections", PLEX_SECTIONS),
        (MediaServer::Jellyfin, "/Library/VirtualFolders", r#"[{"Locations":["/data/Movies"]}]"#),
    ] {
        let server = TestServer::start(vec![Reply::ok(target, answer), Reply::status("/Library/Media/Updated", 204)]);
        let result = client(kind, &server, "key").refresh(&folders(&["/Volumes/Media/Up"])).await;
        assert_eq!(result, Err(ProviderError::UnknownFolders));
        assert_eq!(server.requests().len(), 1);
    }
}

#[tokio::test]
async fn a_check_says_who_answers_and_which_folders_it_has() {
    let jellyfin = TestServer::start(vec![
        Reply::ok("/System/Info", r#"{"ServerName":"Attic","Version":"10.11.0"}"#),
        Reply::ok("/Library/VirtualFolders", r#"[{"Name":"Movies","Locations":["/data/Movies"]},{"Name":"x"}]"#),
    ]);
    let expected = ServerInfo { name: "Attic".to_owned(), folders: folders(&["/data/Movies"]) };
    assert_eq!(client(MediaServer::Jellyfin, &jellyfin, "key").check().await, Ok(expected.clone()));

    let plex = TestServer::start(vec![
        Reply::ok(
            "/library/sections",
            r#"{"MediaContainer":{"Directory":[{"key":"1","Location":[{"path":"/data/Movies"}]}]}}"#,
        ),
        Reply::ok("/", r#"{"MediaContainer":{"friendlyName":"Attic"}}"#),
    ]);
    assert_eq!(client(MediaServer::Plex, &plex, "token").check().await, Ok(expected));

    let refuses = TestServer::start(vec![Reply::status("/System/Info", 403)]);
    let answer = client(MediaServer::Jellyfin, &refuses, "key").check().await;
    assert_eq!(answer, Err(ProviderError::RejectedKey));
}

#[tokio::test]
async fn kodi_tells_what_was_watched() {
    let server = TestServer::start(vec![
        Reply::ok(
            "/jsonrpc",
            r#"{"id":1,"jsonrpc":"2.0","result":{"limits":{"total":2},"movies":[
            {"movieid":1,"label":"Up","playcount":2,"lastplayed":"2026-02-27 22:17:00","uniqueid":{"tmdb":"14160","odd":"1"}},
            {"movieid":2,"label":"Heat","playcount":0,"lastplayed":"","uniqueid":{"tmdb":"949"}}]}}"#,
        ),
        Reply::ok("/jsonrpc", r#"{"result":{"tvshows":[{"tvshowid":4,"uniqueid":{"tvdb":"7"}}]}}"#),
        Reply::ok(
            "/jsonrpc",
            r#"{"result":{"episodes":[
            {"episodeid":9,"tvshowid":4,"season":1,"episode":2,"playcount":1,"lastplayed":""},
            {"episodeid":10,"tvshowid":5,"season":1,"episode":2,"playcount":1,"lastplayed":""}]}}"#,
        ),
    ]);
    let watched = client(MediaServer::Kodi, &server, "kodi pass word").watched().await.unwrap();
    assert_eq!(watched.len(), 2, "one is not watched, one is of no known show");
    assert_eq!((&watched[0].ids[..], watched[0].kind), (&[id(Provider::Tmdb, "14160")][..], EntryKind::Movie));
    let last = watched[0].value.last.unwrap();
    // The time zone of this computer.
    assert!((last.0 - Timestamp(1_772_230_620).0).abs() <= 14 * 3600, "{last:?}");
    let episode = EntryKind::Episode(EpisodeNumber { season: 1, episode: 2 });
    assert_eq!((&watched[1].ids[..], watched[1].kind), (&[id(Provider::Tvdb, "7")][..], episode));
    assert_eq!(watched[1].value, Watched { plays: 1, last: None });
    // kodi:pass word
    assert!(server.requests()[0].contains("authorization: Basic a29kaTpwYXNzIHdvcmQ="));
}

#[tokio::test]
async fn kodi_works_without_a_password_and_reports_errors() {
    let server = TestServer::start(vec![Reply::ok("/jsonrpc", r#"{"error":{"code":-32601},"id":1}"#)]);
    let kodi = MediaServerClient::new(MediaServer::Kodi, &server.url, None).unwrap();
    assert_eq!(kodi.refresh(&folders(&["smb://nas/Movies/Up"])).await, Err(ProviderError::InvalidAnswer));
    let request = server.requests()[0].clone();
    assert!(!request.contains("authorization"));
    assert_eq!(body(&request)["params"]["directory"], "smb://nas/Movies/Up/");
    assert_eq!(MediaServerClient::new(MediaServer::Plex, &server.url, None).err(), Some(ProviderError::MissingKey));
}

const PLAYED_MOVIE: &str = r#"{"Id":"m1","Name":"Up","ProductionYear":2009,"ProviderIds":{"Tmdb":"14160","TmdbCollection":"1","Imdb":""},"UserData":{"Played":true,"PlayCount":2,"LastPlayedDate":"2026-02-27T22:17:00.0000000Z"}}"#;

fn emby_items(items: &[&str], total: usize) -> String {
    format!(r#"{{"Items":[{}],"TotalRecordCount":{total},"StartIndex":0}}"#, items.join(","))
}

/// A client can only read, and no address tells the secret.
fn has_only_read(server: &TestServer, secret: &str) {
    let targets = server.targets();
    assert_ne!(targets, Vec::<String>::new());
    // Every other method stands before the path.
    assert!(targets.iter().all(|target| target.starts_with('/') && !target.contains(secret)), "{targets:?}");
}

#[tokio::test]
async fn jellyfin_and_emby_tell_page_by_page_what_one_user_has_watched() {
    let not_played = r#"{"Id":"m2","Name":"Heat","ProviderIds":{"Tmdb":"949"},"UserData":{"Played":false}}"#;
    // A file that ends with the fourth episode; then one of a show without ids and without numbers.
    let double = r#"{"Id":"e1","SeriesId":"s1","SeriesName":"Dark","ParentIndexNumber":1,"IndexNumber":2,"IndexNumberEnd":4,"ProviderIds":{"Tvdb":"12"},"UserData":{"Played":true,"PlayCount":0}}"#;
    let odd = r#"{"Id":"e2","SeriesId":"s2","SeriesName":"Odd","IndexNumber":-1,"ProviderIds":{"Tvdb":null},"UserData":{"Played":true,"PlayCount":1}}"#;
    let shows = [r#"{"Id":"s1","ProviderIds":{"Tvdb":"7"},"UserData":{"Played":false}}"#, r#"{"Id":"s2"}"#];
    for kind in [MediaServer::Jellyfin, MediaServer::Emby] {
        let server = TestServer::start(vec![
            Reply::ok("/Users", r#"[{"Id":"a1","Name":"Anna","Policy":{}},{"Id":"b2","Name":"Ben"}]"#),
            Reply::ok("/Items?UserId=b2&IncludeItemTypes=Movie", &emby_items(&[PLAYED_MOVIE], 2)),
            Reply::ok("/Items?UserId=b2&IncludeItemTypes=Movie", &emby_items(&[not_played], 2)),
            // Without a count, an empty page is the end.
            Reply::ok("/Items?UserId=b2&IncludeItemTypes=Episode", &emby_items(&[double], 0)),
            Reply::ok("/Items?UserId=b2&IncludeItemTypes=Episode", &emby_items(&[odd], 0)),
            Reply::ok("/Items?UserId=b2&IncludeItemTypes=Episode", &emby_items(&[], 0)),
            Reply::ok("/Items?UserId=b2&IncludeItemTypes=Series", &emby_items(&shows, 2)),
        ]);
        let client = client(kind, &server, "topsecret");
        let users = client.users().await.unwrap();
        assert_eq!(users.iter().map(|user| user.name.as_str()).collect::<Vec<_>>(), ["Anna", "Ben"]);
        let plays = client.plays(Some(&users[1].id)).await.unwrap();

        let watched = Watched { plays: 2, last: Some(Timestamp(1_772_230_620)) };
        let up = Play { title: "Up (2009)".to_owned(), ids: vec![id(Provider::Tmdb, "14160")], episode: None, watched };
        assert_eq!(plays[0], up);
        let episodes: Vec<_> = plays[1..]
            .iter()
            .map(|play| (play.title.as_str(), play.ids.clone(), play.episode.clone().unwrap()))
            .collect();
        let show = || vec![id(Provider::Tvdb, "7")];
        let number = Some(EpisodeNumber { season: 1, episode: 2 });
        let expected = [
            ("Dark", show(), PlayedEpisode { number, ids: vec![id(Provider::Tvdb, "12")], last: Some(4) }),
            ("Odd", Vec::new(), PlayedEpisode { number: None, ids: Vec::new(), last: None }),
        ];
        assert_eq!(episodes, expected);
        assert_eq!(plays[1].watched, Watched { plays: 1, last: None }, "marked by hand");

        let targets = server.targets();
        assert!(targets[1].contains("StartIndex=0") && targets[2].contains("StartIndex=1"), "{targets:?}");
        assert!(targets[1].contains("IsPlayed=true") && !targets.last().unwrap().contains("IsPlayed"), "{targets:?}");
        has_only_read(&server, "topsecret");
        assert_eq!(client.plays(None).await, Err(ProviderError::UnsupportedId));
    }
}

#[tokio::test]
async fn plex_tells_what_the_owner_of_the_token_has_watched() {
    let sections = r#"{"MediaContainer":{"Directory":[{"key":"1","type":"movie"},{"key":"2","type":"show"},{"key":"3","type":"artist"}]}}"#;
    let page = |items: &str, more: &str| format!(r#"{{"MediaContainer":{{"size":1{more},"Metadata":[{items}]}}}}"#);
    let up = r#"{"ratingKey":"10","guid":"plex://movie/1","title":"Up","year":2009,"viewCount":2,"lastViewedAt":1772230620,"Guid":[{"id":"imdb://tt1049413"},{"id":"tmdb://14160"}]}"#;
    let heat = r#"{"ratingKey":"11","title":"Heat","Guid":[{"id":"tmdb://949"}]}"#;
    let episode = r#"{"ratingKey":"22","title":"Lies","grandparentRatingKey":"20","grandparentTitle":"Dark","parentIndex":0,"index":2,"viewCount":1,"Guid":[{"id":"tvdb://12"}]}"#;
    let show = r#"{"ratingKey":"20","title":"Dark","Guid":[{"id":"tvdb://7"}]}"#;
    let server = TestServer::start(vec![
        Reply::ok("/library/sections/1/all?type=1&", &page(up, r#","offset":0,"totalSize":2"#)),
        Reply::ok("/library/sections/1/all?type=1&", &page(heat, r#","offset":1,"totalSize":2"#)),
        // Not in pages at all.
        Reply::ok("/library/sections/2/all?type=4&", &page(episode, "")),
        Reply::ok("/library/sections/2/all?type=2&", &page(show, "")),
        Reply::ok("/library/sections", sections),
    ]);
    let client = client(MediaServer::Plex, &server, "topsecret");
    let plays = client.plays(None).await.unwrap();
    assert_eq!(plays.len(), 2, "{plays:?}");
    assert_eq!((plays[0].title.as_str(), plays[0].episode.is_none()), ("Up (2009)", true));
    assert_eq!(plays[0].ids, [id(Provider::Imdb, "tt1049413"), id(Provider::Tmdb, "14160")]);
    assert_eq!(plays[0].watched, Watched { plays: 2, last: Some(Timestamp(1_772_230_620)) });
    let number = Some(EpisodeNumber { season: 0, episode: 2 });
    assert_eq!((plays[1].title.as_str(), &plays[1].ids[..]), ("Dark", &[id(Provider::Tvdb, "7")][..]));
    assert_eq!(plays[1].episode, Some(PlayedEpisode { number, ids: vec![id(Provider::Tvdb, "12")], last: None }));

    let requests = server.requests();
    assert_eq!(requests.len(), 5, "{:?}", server.targets());
    assert!(requests[1].contains("x-plex-container-start: 0") && requests[2].contains("x-plex-container-start: 1"));
    assert!(requests[1].contains("unwatched=0") && !requests[4].contains("unwatched"));
    has_only_read(&server, "topsecret");
    assert_eq!(client.users().await, Err(ProviderError::UnsupportedId));
}

#[tokio::test]
async fn half_a_list_is_none() {
    let movies = "/Items?UserId=a1&IncludeItemTypes=Movie";
    for (code, expected) in [(401, ProviderError::RejectedKey), (500, ProviderError::Unavailable)] {
        let replies = vec![Reply::ok(movies, &emby_items(&[PLAYED_MOVIE], 2)), Reply::status(movies, code)];
        let server = TestServer::start(replies);
        assert_eq!(client(MediaServer::Jellyfin, &server, "key").plays(Some("a1")).await, Err(expected));
    }
    // One was taken away, or marked as not watched, while the list was read: the next page lacks the one that moved up.
    let shorter = [emby_items(&[PLAYED_MOVIE], 3), emby_items(&[PLAYED_MOVIE], 2), emby_items(&[], 2)];
    let mut replies: Vec<_> = shorter.iter().map(|page| Reply::ok(movies, page)).collect();
    replies.push(Reply::ok("/Items", &emby_items(&[], 0)));
    let server = TestServer::start(replies);
    let plays = client(MediaServer::Jellyfin, &server, "key").plays(Some("a1")).await;
    assert_eq!(plays, Err(ProviderError::InvalidAnswer));
    // The server is there, but the list does not end.
    let endless = TestServer::start(vec![Reply::ok("/Items", &emby_items(&[PLAYED_MOVIE], 0))]);
    let client = client(MediaServer::Jellyfin, &endless, "key");
    let stopped = tokio::time::timeout(Duration::from_millis(300), client.plays(Some("a1"))).await;
    assert!(stopped.is_err(), "it can be stopped");
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Also with everything the HTTP library has to say.
#[tokio::test]
async fn neither_secrets_nor_folders_get_into_the_log() {
    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_ansi(false);
    let guard = tracing::subscriber::set_default(subscriber.with_writer(move || writer.clone()).finish());
    let server = TestServer::start(vec![Reply::status("/", 500)]);
    for kind in [MediaServer::Jellyfin, MediaServer::Emby, MediaServer::Plex, MediaServer::Kodi] {
        // A line that another test logs for the first time while this one begins to listen can stay off otherwise.
        tracing::callsite::rebuild_interest_cache();
        let client = client(kind, &server, "topsecret topsecret");
        assert!(client.refresh(&folders(&["/data/Private Title"])).await.is_err());
        assert!(client.check().await.is_err());
        assert!(client.plays(Some("Private")).await.is_err());
    }
    let trakt = crate::Trakt::at("topsecret topsecret", &server.url, &server.url).unwrap();
    assert!(trakt.refresh("topsecret").await.is_err());
    assert!(trakt.check().await.is_err());
    drop(guard);
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("server answered"), "the log works: {log}");
    for private in ["topsecret", "Private", "dG9wc2VjcmV0"] {
        assert!(!log.contains(private), "{private} is in the log");
    }
}
