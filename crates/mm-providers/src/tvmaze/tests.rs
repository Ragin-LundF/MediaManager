use mm_domain::metadata::PersonRole;
use mm_domain::scraped::MatchReason;
use mm_domain::tv::{EpisodeNumber, ShowStatus};
use time::macros::date;

use super::*;
use crate::matching::clear_match;
use crate::test_support::{Reply, TestServer, german, id, query};

const SEARCH: &str = include_str!("../../tests/fixtures/tvmaze/search.json");
const AKAS: &str = include_str!("../../tests/fixtures/tvmaze/akas.json");
const SHOW: &str = include_str!("../../tests/fixtures/tvmaze/show.json");
const EPISODES: &str = include_str!("../../tests/fixtures/tvmaze/episodes.json");

fn server() -> TestServer {
    TestServer::start(vec![
        Reply::ok("/search/shows", SEARCH),
        Reply::ok("/shows/27436/akas", AKAS),
        Reply::ok("/shows/27436/episodes", EPISODES),
        Reply::ok("/shows/27436", SHOW),
        Reply::status("/lookup/shows?imdb=tt6468322", 301).header("Location: /shows/27436"),
    ])
}

#[tokio::test]
async fn a_german_title_is_found_through_the_alternative_titles() {
    let server = server();
    let results = TvMaze::with_url(&server.url).search_shows(&query("Haus des Geldes", 2017), &german()).await.unwrap();
    let show = clear_match(&results).unwrap();
    assert_eq!((show.title.as_str(), show.year), ("La Casa de Papel", Some(2017)));
    assert_eq!(show.reasons, [MatchReason::SameAlternativeTitle, MatchReason::YearFits]);
}

#[tokio::test]
async fn a_clear_result_needs_one_request() {
    let server = server();
    TvMaze::with_url(&server.url).search_shows(&query("La casa de papel", 2017), &german()).await.unwrap();
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn a_show_comes_with_seasons_and_episodes() {
    let server = server();
    let tvmaze = TvMaze::with_url(&server.url);
    let show = tvmaze.show(&id(Provider::Imdb, "tt6468322"), &german()).await.unwrap();

    let metadata = &show.metadata;
    assert_eq!(metadata.title, "Haus des Geldes");
    assert_eq!(metadata.original_title.as_deref(), Some("La Casa de Papel"));
    assert!(metadata.plot.as_ref().is_some_and(|plot| plot.starts_with("A group of")));
    assert_eq!((metadata.status, metadata.ended), (Some(ShowStatus::Ended), Some(date!(2021 - 12 - 03))));
    assert_eq!(metadata.studios, ["Netflix"]);
    for known in [id(Provider::Tvmaze, "27436"), id(Provider::Imdb, "tt6468322"), id(Provider::Tvdb, "327417")] {
        assert!(metadata.ids.contains(&known), "{known:?}");
    }
    assert_eq!(metadata.crew[0].role, PersonRole::Creator);
    assert!(metadata.cast[0].character.is_some());
    assert!(show.artwork.iter().any(|image| image.kind == ArtworkKind::Fanart));

    assert_eq!(show.seasons.iter().map(|season| season.number).collect::<Vec<_>>(), [1, 3, 4, 5]);
    assert_eq!(show.seasons[0].artwork[0].kind, ArtworkKind::Poster);
    assert_eq!(show.episodes[0].numbers.aired, Some(EpisodeNumber { season: 1, episode: 1 }));
    assert_eq!(show.episodes[0].artwork[0].kind, ArtworkKind::Thumb);
    let special = show.episodes.last().unwrap();
    assert_eq!((special.numbers.aired, special.metadata.first_aired), (None, Some(date!(2020 - 04 - 03))));
}

#[tokio::test]
async fn unknown_kinds_of_ids_are_told_apart_from_unknown_ids() {
    let server = server();
    let tvmaze = TvMaze::with_url(&server.url);
    let lookup = async |id| tvmaze.lookup_show(&id, &german()).await.err();
    assert_eq!(lookup(id(Provider::Tvdb, "1")).await, Some(ProviderError::NotFound));
    assert_eq!(lookup(id(Provider::Tmdb, "1")).await, Some(ProviderError::UnsupportedId));
    assert_eq!(lookup(id(Provider::Tvmaze, "../people/1")).await, Some(ProviderError::UnsupportedId));
}
