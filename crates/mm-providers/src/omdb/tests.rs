use super::*;
use crate::test_support::{Reply, TestServer};

const MOVIE: &str = include_str!("../../tests/fixtures/omdb/movie.json");

async fn ask(server: &TestServer) -> Result<Vec<Rating>, ProviderError> {
    Omdb::with_url("secret", &server.url).unwrap().ratings("tt0113277").await
}

#[tokio::test]
async fn ratings_of_three_sources_come_with_one_request() {
    let server = TestServer::start(vec![Reply::ok("/?i=tt0113277", MOVIE)]);
    let rating = |provider, value, max, votes| Rating { provider, value, max, votes };
    let expected = [
        rating(Provider::Imdb, 8.3, 10.0, 1_234_567),
        rating(Provider::RottenTomatoes, 88.0, 100.0, 0),
        rating(Provider::Metacritic, 76.0, 100.0, 0),
    ];
    assert_eq!(ask(&server).await.unwrap(), expected);
    assert!(server.targets()[0].starts_with("/?i=tt0113277&apikey=secret "));
}

#[tokio::test]
async fn a_title_nobody_rated_has_no_ratings() {
    let body = r#"{"Title":"New","Ratings":[],"imdbRating":"N/A","imdbVotes":"N/A","Response":"True"}"#;
    assert_eq!(ask(&TestServer::start(vec![Reply::ok("/", body)])).await, Ok(Vec::new()));
}

/// OMDb tells errors in a text, some of them with status 200.
#[tokio::test]
async fn a_used_up_day_is_not_a_wrong_key() {
    for (text, error) in [
        ("Request limit reached!", ProviderError::RateLimited),
        ("Invalid API key!", ProviderError::RejectedKey),
        ("Incorrect IMDb ID.", ProviderError::NotFound),
    ] {
        let body = format!(r#"{{"Response":"False","Error":"{text}"}}"#);
        let server = TestServer::start(vec![Reply::ok("/", &body)]);
        assert_eq!(ask(&server).await, Err(error), "{text}");
        if error != ProviderError::NotFound {
            let server = TestServer::start(vec![Reply::ok("/", &body).with_status(401)]);
            assert_eq!(ask(&server).await, Err(error), "{text} with status 401");
            assert_eq!(server.requests().len(), 1);
        }
    }
    assert_eq!(Omdb::new("").err(), Some(ProviderError::MissingKey));
}
