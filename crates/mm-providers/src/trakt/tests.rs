use mm_domain::metadata::Provider;
use mm_domain::tv::EpisodeNumber;

use super::*;
use crate::test_support::{Reply, TestServer, id};

fn client(server: &TestServer) -> Trakt {
    Trakt::at("client-id client-secret", &server.url, &server.url).unwrap()
}

fn episode(ids: &[ExternalId], season: u32, episode: u32, value: Watched) -> Entry<Watched> {
    Entry { ids: ids.to_vec(), kind: EntryKind::Episode(EpisodeNumber { season, episode }), value }
}

#[tokio::test]
async fn a_login_waits_until_the_user_has_confirmed() {
    let server = TestServer::start(vec![
        Reply::ok(
            "/oauth/device/code",
            r#"{"device_code":"dev","user_code":"AB12","verification_url":"https://auth.trakt.tv/activate","expires_in":600,"interval":5}"#,
        ),
        Reply::status("/oauth/device/token", 400),
        Reply::ok("/oauth/device/token", r#"{"access_token":"a1","refresh_token":"r1","expires_in":604800}"#),
        Reply::status("/oauth/device/token", 418),
    ]);
    let trakt = client(&server);
    let code = trakt.device_code().await.unwrap();
    assert_eq!((code.user_code.as_str(), code.url.as_str()), ("AB12", "https://auth.trakt.tv/activate"));
    assert!(matches!(trakt.login(&code).await, Ok(Login::Waiting)));
    let Ok(Login::Done(tokens)) = trakt.login(&code).await else { panic!("not logged in") };
    assert_eq!((tokens.access.as_str(), tokens.refresh.as_str()), ("a1", "r1"));
    assert!(tokens.expires.0 > OffsetDateTime::now_utc().unix_timestamp() + 600_000);
    assert!(matches!(trakt.login(&code).await, Ok(Login::Ended)));
    let shown = format!("{tokens:?} {code:?}");
    assert!(["a1", "r1", "AB12", "dev"].iter().all(|secret| !shown.contains(secret)), "{shown}");
}

#[tokio::test]
async fn only_pages_of_trakt_are_opened() {
    for url in ["http://trakt.tv/activate", "https://trakt.tv.evil.test/", "https://eviltrakt.tv/", "file:///x"] {
        let body =
            format!(r#"{{"device_code":"d","user_code":"u","verification_url":"{url}","expires_in":1,"interval":1}}"#);
        let server = TestServer::start(vec![Reply::ok("/oauth/device/code", &body)]);
        assert_eq!(client(&server).device_code().await.err(), Some(ProviderError::InvalidAnswer), "{url}");
    }
}

#[tokio::test]
async fn all_pages_are_read_until_an_empty_one() {
    let page = |target: &str, body: &str| Reply::ok(target, body).header("X-Pagination-Page: 1");
    let movie = r#"[{"plays":2,"last_watched_at":"2026-02-27T22:17:00.000Z","movie":{"ids":{"trakt":1,"slug":"up","imdb":"tt1049413","tmdb":14160}}}]"#;
    let show = r#"[{"plays":3,"show":{"ids":{"trakt":5,"tvdb":7,"imdb":null}},"seasons":[{"number":1,"episodes":[{"number":2,"plays":1,"last_watched_at":null},{"number":3,"plays":0}]},{"number":2,"episodes":null}]},{"show":{"ids":{}},"seasons":null}]"#;
    let server = TestServer::start(vec![
        page("/sync/watched/movies?page=1", movie),
        page("/sync/watched/movies?page=2", movie),
        page("/sync/watched/movies?page=3", "[]"),
        // Without pages this is everything.
        Reply::ok("/sync/watched/shows?extended=progress&specials=true&page=1", show),
    ]);
    let watched = client(&server).watched("token").await.unwrap();
    let ids = vec![id(Provider::Imdb, "tt1049413"), id(Provider::Tmdb, "14160"), id(Provider::Trakt, "1")];
    let up = Entry { ids, kind: EntryKind::Movie, value: Watched { plays: 2, last: Some(Timestamp(1_772_230_620)) } };
    let show = [id(Provider::Tvdb, "7"), id(Provider::Trakt, "5")];
    assert_eq!(watched, [up.clone(), up, episode(&show, 1, 2, Watched { plays: 1, last: None })]);
    let request = server.requests()[0].clone();
    for header in ["trakt-api-key: client-id", "trakt-api-version: 2", "authorization: Bearer token"] {
        assert!(request.contains(header), "no {header} in {request}");
    }
}

#[tokio::test]
async fn episodes_are_added_below_their_show_and_unknown_ones_counted() {
    let answer = r#"{"added":{"movies":1,"episodes":1},"not_found":{"movies":[{"ids":{}}],"shows":[{"ids":{},"seasons":[{"number":1,"episodes":[{"number":3}]}]}],"seasons":[],"episodes":[]}}"#;
    let server = TestServer::start(vec![Reply::ok("/sync/history", answer).with_status(201)]);
    let ids = [id(Provider::Tvdb, "7"), id(Provider::Tvmaze, "9"), id(Provider::Tmdb, "none")];
    let unknown = Watched::default();
    let movie = Entry { ids: vec![id(Provider::Imdb, "tt1")], kind: EntryKind::Movie, value: unknown };
    let known = Watched { plays: 4, last: Some(Timestamp(0)) };
    let plays = [movie, episode(&ids, 1, 2, known), episode(&ids, 1, 3, unknown), episode(&ids, 2, 1, unknown)];
    assert_eq!(client(&server).add_plays("token", &plays).await, Ok(2));
    let request = server.requests()[0].clone();
    let body: Value = serde_json::from_str(request.lines().last().unwrap()).unwrap();
    let expected = json!({
        "movies": [{ "ids": { "imdb": "tt1" }, "watched_at": "unknown" }],
        "shows": [{ "ids": { "tvdb": 7 }, "seasons": [
            { "number": 1, "episodes": [
                { "number": 2, "watched_at": "1970-01-01T00:00:00Z" }, { "number": 3, "watched_at": "unknown" },
            ] },
            { "number": 2, "episodes": [{ "number": 1, "watched_at": "unknown" }] },
        ] }],
    });
    assert_eq!(body, expected);
}

/// A play that arrived although no answer came back would count twice.
#[tokio::test]
async fn plays_are_never_sent_again_after_a_failure() {
    let play = Entry { ids: vec![id(Provider::Imdb, "tt1")], kind: EntryKind::Movie, value: Watched::default() };
    for (status, error) in
        [(502, ProviderError::Unavailable), (420, ProviderError::AccountLimit), (401, ProviderError::RejectedKey)]
    {
        let server = TestServer::start(vec![Reply::status("/sync/history", status)]);
        assert_eq!(client(&server).add_plays("token", std::slice::from_ref(&play)).await, Err(error));
        assert_eq!(server.requests().len(), 1);
    }
}

#[tokio::test]
async fn a_refused_refresh_is_not_the_same_as_no_connection() {
    let refused = r#"{"error":"invalid_grant"}"#;
    for (reply, error) in [
        (Reply::ok("/oauth/token", refused).with_status(400), ProviderError::RejectedKey),
        (Reply::status("/oauth/token", 503), ProviderError::Unavailable),
    ] {
        let server = TestServer::start(vec![reply]);
        assert_eq!(client(&server).refresh("old").await, Err(error));
    }
}

#[tokio::test]
async fn only_a_refused_token_ends_a_login() {
    let forbidden = TestServer::start(vec![Reply::status("/", 403)]);
    assert_eq!(client(&forbidden).refresh("old").await, Err(ProviderError::Refused));
    assert_eq!(client(&forbidden).add_plays("token", &[]).await, Err(ProviderError::Refused));
    let tired = TestServer::start(vec![
        Reply::ok(
            "/oauth/device/code",
            r#"{"device_code":"d","user_code":"u","verification_url":"https://trakt.tv/activate","expires_in":9,"interval":5}"#,
        ),
        Reply::status("/oauth/device/token", 429),
    ]);
    let trakt = client(&tired);
    let code = trakt.device_code().await.unwrap();
    assert!(matches!(trakt.login(&code).await, Ok(Login::SlowDown)));
    assert_eq!(tired.requests().len(), 2, "not asked again at once");
}

#[test]
fn movies_are_not_looked_up_by_ids_of_series() {
    let ids = [id(Provider::Tvdb, "7")];
    assert!(!Trakt::can_find(&ids, EntryKind::Movie) && Trakt::can_find(&ids, EntryKind::Show));
    let movie = Entry { ids: vec![ids[0].clone(), id(Provider::Imdb, "tt1")], kind: EntryKind::Movie, value: () };
    assert_eq!(body(&[movie], |()| json!({}))["movies"], json!([{ "ids": { "imdb": "tt1" } }]));
}
