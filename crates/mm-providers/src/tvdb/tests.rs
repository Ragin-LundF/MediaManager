use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::tv::{EpisodeNumber, OrderKind, ShowStatus};
use time::macros::date;

use super::*;
use crate::matching::clear_match;
use crate::provider::{ArtworkTarget, MovieProvider, ShowProvider};
use crate::test_support::{Reply, TestServer, german, id, query};

const SERIES: &str = include_str!("../../tests/fixtures/tvdb/series.json");
const MOVIE: &str = include_str!("../../tests/fixtures/tvdb/movie.json");
const SEARCH: &str = include_str!("../../tests/fixtures/tvdb/search.json");

fn token(token: &str) -> Reply {
    Reply::ok("/login", &format!(r#"{{"status":"success","data":{{"token":"{token}"}}}}"#))
}

/// `episodes`: id, number and the rest of the record.
fn episodes(episodes: &[(u32, u32, &str)], next: &str) -> String {
    let episodes: Vec<String> = episodes
        .iter()
        .map(|(id, number, more)| format!(r#"{{"id":{id},"seasonNumber":1,"number":{number}{more}}}"#))
        .collect();
    format!(r#"{{"data":{{"episodes":[{}]}},"links":{{"next":{next}}}}}"#, episodes.join(","))
}

fn tvdb(server: &TestServer) -> Tvdb {
    Tvdb::with_url("key", &server.url).unwrap()
}

#[tokio::test]
async fn one_login_serves_many_requests_until_the_token_expires() {
    let server = TestServer::start(vec![
        token("first"),
        token("second"),
        Reply::ok("/movies/148/extended", MOVIE),
        Reply::status("/movies/148/extended", 401),
        Reply::ok("/movies/148/extended", MOVIE),
    ]);
    let tvdb = Tvdb::with_url(" key  1234 ", &server.url).unwrap();
    let id = id(Provider::Tvdb, "148");
    for _ in 0..2 {
        tvdb.movie(&id, &german()).await.unwrap();
    }
    let requests = server.requests();
    let targets: Vec<&str> = requests.iter().filter_map(|request| request.split(['?', ' ']).next()).collect();
    let movie = "/movies/148/extended";
    assert_eq!(targets, ["POST", movie, movie, "POST", movie]);
    assert!(requests[0].ends_with(r#"{"apikey":"key","pin":"1234"}"#), "{}", requests[0]);
    assert!(requests[1].contains("Bearer first") && requests[4].contains("Bearer second"));
}

#[tokio::test]
async fn requests_side_by_side_renew_the_token_once() {
    let mut replies = vec![token("first"), token("second"), Reply::ok("/movies/148/extended", MOVIE)];
    for number in 1..=4 {
        let path = format!("/movies/{number}/extended");
        replies.extend([Reply::status(&path, 401), Reply::ok(&path, MOVIE)]);
    }
    let server = TestServer::start(replies);
    let (tvdb, locale) = (tvdb(&server), german());
    let movie = |number: &'static str| {
        let (tvdb, locale) = (&tvdb, &locale);
        async move { tvdb.movie(&id(Provider::Tvdb, number), locale).await.map(drop) }
    };
    movie("148").await.unwrap();
    let answers = tokio::join!(movie("1"), movie("2"), movie("3"), movie("4"));
    assert_eq!(answers, (Ok(()), Ok(()), Ok(()), Ok(())));
    assert_eq!(server.requests().iter().filter(|request| request.starts_with("POST")).count(), 2);
}

#[tokio::test]
async fn a_rejected_key_is_told() {
    for status in [400, 401] {
        let server = TestServer::start(vec![Reply::status("/login", status)]);
        let answer = tvdb(&server).movie(&id(Provider::Tvdb, "148"), &german()).await;
        assert_eq!(answer.err(), Some(ProviderError::RejectedKey), "{status}");
        assert_eq!(server.requests().len(), 1);
    }
    assert_eq!(Tvdb::new(" ").err(), Some(ProviderError::MissingKey));
}

#[tokio::test]
async fn a_search_finds_translated_titles() {
    let server = TestServer::start(vec![token("t"), Reply::ok("/search?query=Haus", SEARCH)]);
    let results = tvdb(&server).search_shows(&query("Haus des Geldes", 2017), &german()).await.unwrap();
    let show = clear_match(&results).unwrap();
    assert_eq!((show.id.value.as_str(), show.title.as_str()), ("334824", "Haus des Geldes"));
    assert_eq!(show.original_title.as_deref(), Some("La Casa de Papel"));
    assert_eq!(show.overview.as_deref(), Some("Ein Überfall."));
}

#[tokio::test]
async fn a_movie_is_found_by_its_imdb_id() {
    let remote = r#"{"data":[{"series":{"id":7}},{"movie":{"id":148}}]}"#;
    let server = TestServer::start(vec![
        token("t"),
        Reply::ok("/search/remoteid/tt0113277", remote),
        Reply::ok("/movies/148/extended", MOVIE),
    ]);
    let tvdb = tvdb(&server);
    let movie = tvdb.movie(&id(Provider::Imdb, "tt0113277"), &german()).await.unwrap();
    let metadata = &movie.metadata;
    assert_eq!((metadata.title.as_str(), metadata.runtime_minutes), ("Heat", Some(170)));
    assert_eq!(metadata.plot.as_deref(), Some("Ein Dieb und ein Polizist."));
    assert_eq!(metadata.release_date, Some(date!(1995 - 12 - 15)));
    let ids = [id(Provider::Tvdb, "148"), id(Provider::Imdb, "tt0113277"), id(Provider::Tmdb, "949")];
    assert_eq!(metadata.ids, ids);
    assert!(metadata.trailers[0].url.ends_with("de"));
    let images: Vec<(ArtworkKind, &str)> = movie.artwork.iter().map(|image| (image.kind, image.url.as_str())).collect();
    let expected = [
        (ArtworkKind::Fanart, "https://artworks.thetvdb.com/banners/movies/148/backgrounds/1.jpg"),
        (ArtworkKind::Poster, "https://artworks.thetvdb.com/banners/movies/148/posters/main.jpg"),
    ];
    assert_eq!(images, expected);

    for unknown in [id(Provider::Tmdb, "949"), id(Provider::Imdb, "../login"), id(Provider::Tvdb, "x")] {
        assert_eq!(tvdb.movie(&unknown, &german()).await.err(), Some(ProviderError::UnsupportedId));
    }
}

#[tokio::test]
async fn a_show_has_the_texts_of_the_best_language() {
    let original =
        r#","name":"原題","overview":"原文","aired":"2017-12-01","runtime":50,"absoluteNumber":1,"image":"/e1.jpg""#;
    let server = TestServer::start(vec![
        token("t"),
        Reply::ok("/series/334824/extended", SERIES),
        Reply::ok("/series/334824/episodes/official/deu", &episodes(&[(1, 1, r#","name":"Geheimnisse""#)], "null")),
        Reply::ok(
            "/series/334824/episodes/official/eng",
            &episodes(&[(1, 1, r#","name":"Secrets","overview":"It begins.""#), (2, 2, r#","name":"Lies""#)], "null"),
        ),
        Reply::ok("/series/334824/episodes/official?page=0", &episodes(&[(1, 1, original)], r#""page 1""#)),
        Reply::ok(
            "/series/334824/episodes/official?page=1",
            &episodes(&[(2, 2, r#","name":"二""#), (3, 3, r#","name":"三","runtime":0"#)], "null"),
        ),
    ]);
    let tvdb = tvdb(&server);
    let show = tvdb.show(&id(Provider::Tvdb, "334824"), &german()).await.unwrap();

    let metadata = &show.metadata;
    assert_eq!((metadata.title.as_str(), metadata.tagline.is_some()), ("Dark - Das Geheimnis", true));
    assert_eq!(metadata.plot.as_deref(), Some("A child disappears."), "from the fallback language");
    assert_eq!((metadata.status, metadata.ended), (Some(ShowStatus::Ended), Some(date!(2020 - 06 - 27))));
    assert_eq!(metadata.certification.as_ref().map(|rating| rating.value.as_str()), Some("FSK 16"));
    assert_eq!(metadata.ids, [id(Provider::Tvdb, "334824"), id(Provider::Imdb, "tt5753856")]);
    assert_eq!(
        metadata.cast.iter().map(|actor| actor.name.as_str()).collect::<Vec<_>>(),
        ["First Actor", "Second Actor"]
    );
    assert_eq!(metadata.crew.len(), 1);

    let names = |images: &[ArtworkCandidate]| -> Vec<String> {
        images.iter().map(|image| image.url.rsplit('/').next().unwrap().to_owned()).collect()
    };
    assert_eq!(names(&show.artwork), ["de.jpg", "en.jpg", "back.jpg"]);
    let seasons: Vec<_> = show.seasons.iter().map(|season| (season.number, names(&season.artwork))).collect();
    assert_eq!(seasons, [(0, vec![]), (1, vec!["s1.jpg".to_owned()]), (2, vec!["s2.jpg".to_owned()])]);
    assert!(show.seasons.iter().all(|season| season.metadata.title.is_empty()), "nothing but generic names");

    let titles: Vec<&str> = show.episodes.iter().map(|episode| episode.metadata.title.as_str()).collect();
    assert_eq!(titles, ["Geheimnisse", "Lies", "三"]);
    let first = &show.episodes[0];
    assert_eq!(first.numbers.aired, Some(EpisodeNumber { season: 1, episode: 1 }));
    assert_eq!((first.numbers.absolute, first.metadata.plot.as_deref()), (Some(1), Some("It begins.")));
    assert_eq!(show.episodes[2].metadata.runtime_minutes, None);

    // Only German: what has no German text stays empty for another source.
    let strict = ScrapeLocale { fallback_language: "de".to_owned(), ..german() };
    let show = tvdb.show(&id(Provider::Tvdb, "334824"), &strict).await.unwrap();
    assert_eq!((show.metadata.plot, show.episodes[1].metadata.title.as_str()), (None, ""));
}

#[tokio::test]
async fn one_image_of_an_episode_needs_not_the_whole_show() {
    let path = "/series/9/episodes/official?page=0&season=1&episodeNumber=2";
    let server =
        TestServer::start(vec![token("t"), Reply::ok(path, &episodes(&[(2, 2, r#","image":"/e2.jpg""#)], "null"))]);
    let target = ArtworkTarget::Episode(EpisodeNumber { season: 1, episode: 2 });
    let images = tvdb(&server).show_artwork(&id(Provider::Tvdb, "9"), target, &german()).await.unwrap();
    assert_eq!(images[0].url, "https://artworks.thetvdb.com/e2.jpg");
    assert_eq!(server.requests().len(), 2);
}

#[tokio::test]
async fn another_order_is_one_with_seasons_of_its_own() {
    let server = TestServer::start(vec![
        token("t"),
        Reply::ok("/series/334824/extended", SERIES),
        Reply::ok("/series/334824/episodes/dvd?page=0", &episodes(&[(2, 1, "")], r#""page 1""#)),
        Reply::ok("/series/334824/episodes/dvd?page=1", &episodes(&[(1, 2, "")], "null")),
    ]);
    let (tvdb, show) = (tvdb(&server), id(Provider::Tvdb, "334824"));
    let orders = tvdb.orders(&show).await.unwrap();
    let found: Vec<_> = orders.iter().map(|order| (order.id.as_str(), order.name.as_str(), order.kind)).collect();
    assert_eq!(found, [("dvd", "DVD Order", OrderKind::Dvd)]);
    let place = |episode| EpisodeNumber { season: 1, episode };
    let numbering = tvdb.numbering(&show, "dvd").await.unwrap();
    assert_eq!(numbering.episodes, [("2", place(1)), ("1", place(2))].map(|(id, place)| (id.to_owned(), place)).into());
}
