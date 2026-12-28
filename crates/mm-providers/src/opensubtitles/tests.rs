use super::*;
use crate::test_server::{Reply, TestServer};

const SECRETS: &str = "key-1 ada pass word";

fn id(provider: Provider, value: &str) -> ExternalId {
    ExternalId { provider, value: value.to_owned() }
}

fn heat() -> SubtitleQuery {
    SubtitleQuery {
        hash: Some("00000000000000ff".to_owned()),
        ids: vec![id(Provider::Tmdb, "949"), id(Provider::Imdb, "tt0113277")],
        title: "Heat".to_owned(),
        year: Some(1995),
        is_episode: false,
        episode: None,
        languages: vec!["pt".to_owned(), "de".to_owned()],
    }
}

fn found(file: u64, language: &str, more: &str) -> String {
    format!(
        r#"{{"id":"{file}","attributes":{{"language":"{language}","release":"Heat.{file}",{more}
           "files":[{{"file_id":{file},"cd_number":1,"file_name":"../../x"}}]}}}}"#
    )
}

fn login() -> Reply {
    Reply::ok("/login", r#"{"user":{"allowed_downloads":20},"base_url":"evil.test","token":"T1","status":200}"#)
}

#[tokio::test]
async fn hits_are_in_the_order_of_their_use() {
    let hits = [
        found(1, "de", r#""ai_translated":true,"download_count":900,"#),
        found(2, "de", r#""download_count":10,"hearing_impaired":true,"from_trusted":null,"#),
        found(3, "pt-BR", r#""download_count":5,"#),
        found(4, "de", r#""moviehash_match":true,"foreign_parts_only":true,"#),
        found(5, "de", r#""moviehash_match":true,"ai_translated":true,"#),
        found(6, "pt-PT", ""),
        r#"{"attributes":{"language":"de","files":[{"file_id":7},{"file_id":8}]}}"#.to_owned(),
    ];
    let server = TestServer::start(vec![Reply::ok("/subtitles", &format!(r#"{{"data":[{}]}}"#, hits.join(",")))]);

    let hits = OpenSubtitles::at(SECRETS, &server.url).unwrap().search(&heat()).await.unwrap();

    assert_eq!(hits.iter().map(|hit| hit.file).collect::<Vec<_>>(), [5, 3, 6, 2, 1, 4], "forced ones are the last");
    assert!(hits[0].fits_file && hits[3].is_sdh && hits[4].is_machine_made && hits[5].is_forced);
    assert_eq!((hits[1].language.as_str(), hits[1].release.as_str()), ("pt-BR", "Heat.3"));
    assert_eq!(hits[2].language, "pt-PT");
    let request = server.requests().remove(0);
    let target = "/subtitles?imdb_id=113277&languages=de%2Cpt-br%2Cpt-pt&moviehash=00000000000000ff ";
    assert!(request.starts_with(target), "{request}");
    assert!(request.contains("api-key: key-1") && request.contains("user-agent: MediaManager v"), "{request}");
    assert!(!request.contains("ada") && !request.contains("authorization"), "a search needs no account");
}

#[tokio::test]
async fn the_title_helps_when_the_ids_do_not() {
    let empty = r#"{"data":[]}"#;
    let server = TestServer::start(vec![Reply::ok("/subtitles", empty)]);
    let query = SubtitleQuery {
        hash: None,
        is_episode: true,
        episode: Some(EpisodeNumber { season: 1, episode: 2 }),
        languages: vec!["en".to_owned()],
        ..heat()
    };

    assert_eq!(OpenSubtitles::at("key-1", &server.url).unwrap().search(&query).await, Ok(Vec::new()));

    let targets = server.targets().into_iter().map(|line| line.replace(" HTTP/1.1", ""));
    let expected = [
        "/subtitles?episode_number=2&languages=en&parent_imdb_id=113277&season_number=1",
        "/subtitles?episode_number=2&languages=en&query=heat&season_number=1",
    ];
    assert_eq!(targets.collect::<Vec<_>>(), expected);
}

#[tokio::test]
async fn the_id_of_a_show_is_never_sent_as_that_of_a_movie() {
    let server = TestServer::start(vec![Reply::ok("/subtitles", r#"{"data":[]}"#)]);
    let languages = vec!["pt-BR".to_owned()];
    let query = SubtitleQuery { hash: None, title: String::new(), is_episode: true, languages, ..heat() };
    OpenSubtitles::at("key-1", &server.url).unwrap().search(&query).await.unwrap();
    assert_eq!(server.targets(), ["/subtitles?languages=pt-br&parent_imdb_id=113277 HTTP/1.1"]);
}

#[tokio::test]
async fn a_download_logs_in_once_and_again_when_the_token_has_ended() {
    let link = r#"{"link":"https://dl.test/a.srt","file_name":"../a","requests":3,"remaining":17}"#;
    let replies =
        vec![login(), Reply::ok("/download", link), Reply::status("/download", 401), Reply::ok("/download", link)];
    let server = TestServer::start(replies);
    let client = OpenSubtitles::at(SECRETS, &server.url).unwrap();

    for _ in 0..2 {
        assert_eq!(client.link(42).await, Ok(("https://dl.test/a.srt".to_owned(), Some(17))));
    }

    let requests = server.requests();
    let logins: Vec<_> = requests.iter().filter(|request| request.contains("/login")).collect();
    assert!(logins.len() == 2 && logins[0].contains(r#"{"password":"pass word","username":"ada"}"#), "{logins:?}");
    assert!(requests[1].contains("authorization: Bearer T1") && requests[1].contains(r#""file_id":42"#));
}

#[tokio::test]
async fn what_the_server_does_not_say_is_unknown() {
    let server = TestServer::start(vec![login(), Reply::ok("/download", r#"{"link":"https://dl.test/a.srt"}"#)]);
    let link = OpenSubtitles::at(SECRETS, &server.url).unwrap().link(1).await;
    assert_eq!(link, Ok(("https://dl.test/a.srt".to_owned(), None)));
}

#[tokio::test]
async fn failures_have_a_reason_and_are_not_repeated() {
    let error = async |status| {
        let server = TestServer::start(vec![login(), Reply::status("/download", status)]);
        let error = OpenSubtitles::at(SECRETS, &server.url).unwrap().link(1).await.unwrap_err();
        (error, server.targets().iter().filter(|target| target.contains("/download")).count())
    };
    assert_eq!(error(406).await, (ProviderError::QuotaUsed, 1));
    assert_eq!(error(500).await, (ProviderError::Unavailable, 1));

    let refusing = TestServer::start(vec![Reply::status("/login", 401)]);
    let client = OpenSubtitles::at(SECRETS, &refusing.url).unwrap();
    assert_eq!(client.quota().await, Err(ProviderError::RejectedKey));
    assert_eq!(refusing.targets().len(), 1);
    let without_account = OpenSubtitles::at("key-1", &refusing.url).unwrap();
    assert_eq!(without_account.link(1).await, Err(ProviderError::MissingKey));
}

#[tokio::test]
async fn the_quota_is_that_of_the_account() {
    let user = r#"{"data":{"allowed_downloads":20,"remaining_downloads":12,"level":"Sub leecher"}}"#;
    let server = TestServer::start(vec![login(), Reply::ok("/infos/user", user)]);
    let quota = OpenSubtitles::at(SECRETS, &server.url).unwrap().quota().await;
    assert_eq!(quota, Ok(SubtitleQuota { left: 12, per_day: 20 }));
}
