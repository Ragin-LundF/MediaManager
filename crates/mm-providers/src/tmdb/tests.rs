use std::sync::Mutex;

use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::metadata::{Certification, PersonRole};
use mm_domain::scraped::MatchReason;
use mm_domain::tv::{AlternativeOrder, EpisodeNumber, OrderKind, ShowStatus};
use time::macros::date;

use super::*;
use crate::matching::clear_match;
use crate::provider::{MovieProvider, MovieSetProvider, SearchQuery, ShowProvider};
use crate::test_support::{Reply, TestServer, german, id, query};

const V3_KEY: &str = "0123456789abcdef0123456789abcdef";
const TOKEN: &str = "invented.read.token";

const MOVIE: &str = include_str!("../../tests/fixtures/tmdb/movie.json");
const SEARCH: &str = include_str!("../../tests/fixtures/tmdb/search_movie.json");
const ALTERNATIVE_TITLES: &str = include_str!("../../tests/fixtures/tmdb/alternative_titles.json");
const SHOW: &str = include_str!("../../tests/fixtures/tmdb/show.json");
const SEASON_DE: &str = include_str!("../../tests/fixtures/tmdb/season_de.json");
const SEASON_EN: &str = include_str!("../../tests/fixtures/tmdb/season_en.json");
const SPECIALS: &str = include_str!("../../tests/fixtures/tmdb/season_specials.json");
const NOTHING_FOUND: &str = r#"{"page":1,"results":[]}"#;

fn tmdb(server: &TestServer) -> Tmdb {
    Tmdb::with_url(TOKEN, &server.url).unwrap()
}

/// The log of the whole process, including the `log` crate.
static LOG: Mutex<Vec<u8>> = Mutex::new(Vec::new());

struct LogWriter;

impl std::io::Write for LogWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        LOG.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// File names of the images of one kind, in order.
fn images(artwork: &[ArtworkCandidate], kind: ArtworkKind) -> Vec<&str> {
    let of_kind = artwork.iter().filter(|image| image.kind == kind);
    of_kind.filter_map(|image| image.url.strip_prefix("https://image.tmdb.org/t/p/original/")).collect()
}

fn fsk(value: &str) -> Certification {
    Certification { country: Some("DE".to_owned()), value: value.to_owned() }
}

#[tokio::test]
async fn a_token_goes_into_the_header_and_a_short_key_into_the_query() {
    let server = TestServer::start(vec![Reply::ok("/movie/129", MOVIE)]);
    let movie = id(Provider::Tmdb, "129");
    tmdb(&server).movie(&movie, &german()).await.unwrap();
    Tmdb::with_url(V3_KEY, &server.url).unwrap().movie(&movie, &german()).await.unwrap();

    let [with_token, with_key] = server.requests().try_into().unwrap();
    assert!(with_token.contains(&format!("authorization: Bearer {TOKEN}")) && !with_token.contains("api_key"));
    assert!(with_key.contains(&format!("api_key={V3_KEY}")) && !with_key.contains("authorization"));
}

/// Listens to everything the HTTP libraries log, on success and on failure.
#[tokio::test]
async fn keys_never_get_into_a_log() {
    tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_ansi(false).with_writer(|| LogWriter).init();
    let server = TestServer::start(vec![Reply::ok("/movie/129", MOVIE), Reply::status("/", 401)]);
    for key in [V3_KEY, TOKEN] {
        for (url, movie) in [(server.url.as_str(), "129"), (&server.url, "1"), ("http://127.0.0.1:1", "1")] {
            let _ = Tmdb::with_url(key, url).unwrap().movie(&id(Provider::Tmdb, movie), &german()).await;
        }
    }
    let log = String::from_utf8(LOG.lock().unwrap().clone()).unwrap();
    assert!(log.contains("provider answered"), "the log is captured");
    assert!(!log.contains(V3_KEY) && !log.contains(TOKEN), "{log}");
}

#[test]
fn unusable_keys_are_refused_without_a_request() {
    assert_eq!(Tmdb::new("  ").err(), Some(ProviderError::MissingKey));
    assert_eq!(Tmdb::new("two\nlines").err(), Some(ProviderError::RejectedKey));
}

#[tokio::test]
async fn search_drops_the_year_when_it_finds_nothing() {
    let server = TestServer::start(vec![
        Reply::ok("/search/movie", NOTHING_FOUND),
        Reply::ok("/search/movie", SEARCH),
        Reply::ok("/movie/", ALTERNATIVE_TITLES),
    ]);
    let results = tmdb(&server).search_movies(&query("Dune", 1985), &german()).await.unwrap();
    let best = clear_match(&results).unwrap();
    assert_eq!((best.id.value.as_str(), best.title.as_str()), ("841", "Der Wüstenplanet"));
    assert_eq!(best.reasons, [MatchReason::SameTitle, MatchReason::YearClose]);
    assert!(results[1].reasons.contains(&MatchReason::YearDiffers));

    let targets = server.targets();
    assert_eq!(targets.len(), 2);
    assert!(targets[0].contains("year=1985") && !targets[1].contains("year="));
}

#[tokio::test]
async fn unclear_results_are_rated_by_alternative_titles_and_runtime() {
    let server =
        TestServer::start(vec![Reply::ok("/search/movie", SEARCH), Reply::ok("/movie/841", ALTERNATIVE_TITLES)]);
    let query = SearchQuery { runtime_minutes: Some(190), ..query("Dune - Extended Edition", 1984) };
    let results = tmdb(&server).search_movies(&query, &german()).await.unwrap();
    assert_eq!(results[0].id, id(Provider::Tmdb, "841"));
    assert_eq!(
        results[0].reasons,
        [MatchReason::SameAlternativeTitle, MatchReason::YearFits, MatchReason::RuntimeDiffers]
    );
}

#[tokio::test]
async fn a_movie_falls_back_field_by_field() {
    let found = format!(r#"{{"movie_results":[{}],"tv_results":[]}}"#, r#"{"id":129,"title":"x"}"#);
    let server = TestServer::start(vec![Reply::ok("/find/tt0245429", &found), Reply::ok("/movie/129", MOVIE)]);
    let movie = tmdb(&server).movie(&id(Provider::Imdb, "tt0245429"), &german()).await.unwrap();
    assert_eq!(server.requests().len(), 2);

    let metadata = &movie.metadata;
    assert_eq!(metadata.title, "Spirited Away");
    assert_eq!(metadata.original_title.as_deref(), Some("千と千尋の神隠し"));
    assert_eq!(metadata.plot.as_deref(), Some("A girl wanders into a world of spirits."));
    assert_eq!(metadata.tagline, None);
    assert_eq!((metadata.year, metadata.release_date), (Some(2001), Some(date!(2001 - 07 - 20))));
    assert_eq!(metadata.certification, Some(fsk("FSK 0")));
    assert_eq!(metadata.countries, ["JP"]);
    assert_eq!(metadata.ids.len(), 3);
    assert_eq!(metadata.set.as_ref().map(|set| set.ids.clone()), Some(vec![id(Provider::Tmdb, "9000")]));

    let cast: Vec<_> = metadata.cast.iter().map(|actor| (actor.name.as_str(), actor.character.as_deref())).collect();
    assert_eq!(cast, [("First Actor", Some("Chihiro (voice)")), ("Second Actor", None)]);
    let crew: Vec<_> = metadata.crew.iter().map(|member| member.role).collect();
    assert_eq!(crew, [PersonRole::Director, PersonRole::Writer]);
    let trailers: Vec<_> = metadata.trailers.iter().map(|trailer| trailer.url.as_str()).collect();
    assert_eq!(
        trailers,
        ["https://www.youtube.com/watch?v=deTrailer_1", "https://www.youtube.com/watch?v=en-Trailer1"]
    );
}

#[tokio::test]
async fn artwork_is_sorted_by_language_then_rating() {
    let server = TestServer::start(vec![Reply::ok("/movie/129", MOVIE)]);
    let artwork = tmdb(&server).movie(&id(Provider::Tmdb, "129"), &german()).await.unwrap().artwork;
    assert_eq!(images(&artwork, ArtworkKind::Poster), ["german.jpg", "german-low.jpg", "english.jpg", "textless.jpg"]);
    assert_eq!(images(&artwork, ArtworkKind::Keyart), ["textless.jpg"]);
    assert_eq!(images(&artwork, ArtworkKind::Landscape), ["titled.jpg"]);
    assert_eq!(images(&artwork, ArtworkKind::Fanart), ["plain.jpg"]);
    assert_eq!(images(&artwork, ArtworkKind::Clearlogo), ["logo.png"]);
    assert_eq!((artwork[0].width, artwork[0].votes, artwork[0].language.as_deref()), (Some(2000), 8, Some("de")));
}

#[tokio::test]
async fn a_show_comes_with_seasons_and_episodes_in_the_best_language() {
    let server = TestServer::start(vec![
        Reply::ok("/tv/1399/season/0", SPECIALS),
        Reply::ok("/tv/1399/season/1?language=de", SEASON_DE),
        Reply::ok("/tv/1399/season/1?language=en", SEASON_EN),
        Reply::ok("/tv/1399", SHOW),
    ]);
    let show = tmdb(&server).show(&id(Provider::Tmdb, "1399"), &german()).await.unwrap();

    let metadata = &show.metadata;
    assert_eq!(
        (metadata.title.as_str(), metadata.plot.as_deref()),
        ("Game of Thrones", Some("Deutsche Beschreibung."))
    );
    assert_eq!(metadata.tagline.as_deref(), Some("Winter Is Coming"));
    assert_eq!((metadata.status, metadata.ended), (Some(ShowStatus::Ended), Some(date!(2019 - 05 - 19))));
    assert_eq!((metadata.runtime_minutes, metadata.certification.clone()), (Some(80), Some(fsk("FSK 16"))));
    assert_eq!(metadata.studios, ["HBO", "Revolution Sun Studios"]);
    assert_eq!(metadata.ids.iter().map(|id| id.value.as_str()).collect::<Vec<_>>(), ["1399", "tt0944947", "121361"]);
    assert_eq!(metadata.cast[0].character.as_deref(), Some("Daenerys Targaryen"));
    assert_eq!(images(&show.artwork, ArtworkKind::Poster), ["show.jpg"]);

    let [specials, first] = &show.seasons[..] else { panic!("{:?}", show.seasons) };
    assert_eq!((specials.number, specials.metadata.title.as_str()), (0, ""));
    assert_eq!((first.metadata.title.as_str(), first.metadata.plot.as_deref()), ("", Some("English season text.")));
    assert_eq!(images(&first.artwork, ArtworkKind::Poster), ["s1-de.jpg", "s1-en.jpg"]);

    let titles: Vec<_> = show.episodes.iter().map(|episode| episode.metadata.title.as_str()).collect();
    assert_eq!(titles, ["Inside", "Der Winter naht", "The Kingsroad", "Folge 3"]);
    let pilot = &show.episodes[1];
    assert_eq!(pilot.numbers.aired, Some(EpisodeNumber { season: 1, episode: 1 }));
    assert_eq!(pilot.metadata.plot.as_deref(), Some("Deutscher Text."));
    assert_eq!(pilot.metadata.cast[0].role, PersonRole::GuestStar);
    assert_eq!(images(&pilot.artwork, ArtworkKind::Thumb), ["still.jpg"]);
    let unrated = &show.episodes[3].metadata;
    assert_eq!((unrated.ratings.len(), unrated.first_aired), (0, None));
}

#[tokio::test]
async fn a_set_without_a_german_text_uses_the_english_one() {
    let details = |overview: &str| {
        format!(r#"{{"id":8091,"name":"Alien Filmreihe","overview":"{overview}","poster_path":"/a.jpg"}}"#)
    };
    let server = TestServer::start(vec![
        Reply::ok("/collection/8091/images", r#"{"id":8091,"backdrops":[],"posters":[]}"#),
        Reply::ok("/collection/8091?language=de", &details("")),
        Reply::ok("/collection/8091?language=en", &details("English text.")),
    ]);
    let set = tmdb(&server).movie_set(&id(Provider::Tmdb, "8091"), &german()).await.unwrap();
    assert_eq!((set.name.as_str(), set.plot.as_deref()), ("Alien Filmreihe", Some("English text.")));
    assert_eq!(images(&set.artwork, ArtworkKind::Poster), ["a.jpg"]);
}

#[tokio::test]
async fn a_set_lists_its_movies_with_one_request() {
    let details = r#"{"id":8091,"name":"Alien Filmreihe","overview":"Text.","parts":[
        {"id":348,"title":"Alien","release_date":"1979-05-25","media_type":"movie"},
        {"id":2,"title":"","original_title":"Alien Next","release_date":""},
        {"id":3,"title":"Alien Later","release_date":null},
        {"id":4,"title":"Alien Someday"},
        {"id":5,"title":null}]}"#;
    let server = TestServer::start(vec![
        Reply::ok("/collection/8091/images", r#"{"id":8091,"backdrops":[],"posters":[]}"#),
        Reply::ok("/collection/8091", details),
    ]);
    let (tmdb, set) = (tmdb(&server), id(Provider::Tmdb, "8091"));
    let movies = tmdb.set_movies(&set, &german()).await.unwrap();
    assert_eq!(server.requests().len(), 1);
    let found: Vec<_> =
        movies.iter().map(|movie| (movie.id.value.as_str(), movie.title.as_str(), movie.release_date)).collect();
    let expected = [
        ("348", "Alien", Some(date!(1979 - 05 - 25))),
        ("2", "Alien Next", None),
        ("3", "Alien Later", None),
        ("4", "Alien Someday", None),
    ];
    assert_eq!(found, expected);
    assert_eq!(tmdb.movie_set(&set, &german()).await.unwrap().movies, movies);
}

#[tokio::test]
async fn ids_cannot_change_the_request_path() {
    let server = TestServer::start(vec![Reply::ok("/", "{}")]);
    let tmdb = tmdb(&server);
    for bad in [id(Provider::Tmdb, "../account"), id(Provider::Imdb, "tt1/../../account"), id(Provider::Trakt, "1")] {
        assert_eq!(tmdb.lookup_movie(&bad, &german()).await, Err(ProviderError::UnsupportedId));
    }
    assert_eq!(server.requests().len(), 0);
}

#[tokio::test]
async fn an_episode_group_numbers_episodes_by_their_place() {
    let groups = r#"{"results":[
        {"id":"g1","name":"DVD Order","type":3,"episode_count":3,"group_count":2},
        {"id":"g2","name":"Nothing yet","type":5,"episode_count":0,"group_count":0},
        {"id":"g3","name":"Of a new type","type":99,"episode_count":3,"group_count":1}],"id":1399}"#;
    let group = r#"{"id":"g1","name":"DVD Order","type":3,"groups":[
        {"id":"a","name":"Specials","order":0,"episodes":[{"id":63,"season_number":1,"episode_number":3,"order":0}]},
        {"id":"b","name":"The Storm","order":1,"episodes":[
            {"id":62,"season_number":1,"episode_number":2,"order":0},
            {"id":61,"season_number":1,"episode_number":1,"order":1}]},
        {"id":"c","name":"Season 2","order":2,"episodes":[]},
        {"id":"d","name":"","order":3,"episodes":[{"id":72,"order":1},{"id":71,"order":0},{"id":73,"order":1}]},
        {"id":"e","name":"","order":3,"episodes":[{"id":74,"order":0},{"id":71,"order":1}]}]}"#;
    let server =
        TestServer::start(vec![Reply::ok("/tv/1399/episode_groups", groups), Reply::ok("/tv/episode_group/g1", group)]);
    let (tmdb, show) = (tmdb(&server), id(Provider::Tmdb, "1399"));
    let orders = tmdb.orders(&show).await.unwrap();
    let dvd = AlternativeOrder {
        provider: Provider::Tmdb,
        id: "g1".to_owned(),
        name: "DVD Order".to_owned(),
        kind: OrderKind::Dvd,
    };
    assert_eq!(orders, [dvd]);
    let numbering = tmdb.numbering(&show, "g1").await.unwrap();
    assert_eq!(numbering.seasons, [(1, "The Storm".to_owned())]);
    let place = |season, episode| EpisodeNumber { season, episode };
    let expected = [("61", place(1, 2)), ("62", place(1, 1)), ("63", place(0, 1))];
    // Two of one place follow each other, and none gets a place twice.
    let expected = expected.into_iter().chain([
        ("71", place(3, 1)),
        ("72", place(3, 2)),
        ("73", place(3, 3)),
        ("74", place(3, 4)),
    ]);
    assert_eq!(numbering.episodes, expected.map(|(id, place)| (id.to_owned(), place)).collect());
}
