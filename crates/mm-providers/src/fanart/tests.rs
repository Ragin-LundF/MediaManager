use super::*;
use crate::test_support::{Reply, TestServer, german, id};

const MOVIE: &str = include_str!("../../tests/fixtures/fanart/movie.json");
const ARTIST: &str = include_str!("../../tests/fixtures/fanart/artist.json");
const SHOW: &str = include_str!("../../tests/fixtures/fanart/show.json");

fn names(images: &[ArtworkCandidate], kind: ArtworkKind) -> Vec<&str> {
    let images = images.iter().filter(|image| image.kind == kind);
    images.filter_map(|image| image.url.rsplit('/').next()).collect()
}

#[tokio::test]
async fn images_of_a_movie_come_by_language_then_quality_then_likes() {
    let server = TestServer::start(vec![Reply::ok("/movies/949", MOVIE)]);
    let fanart = FanartTv::with_url(" secret ", &server.url).unwrap();
    let ids = [id(Provider::Imdb, "tt0113277"), id(Provider::Tmdb, "949")];
    let images = fanart.movie_artwork(&ids, &german()).await.unwrap();

    assert_eq!(names(&images, ArtworkKind::Poster), ["de.jpg", "en.jpg"], "nothing in a foreign language");
    assert_eq!(names(&images, ArtworkKind::Fanart), ["b.jpg", "a.jpg"]);
    assert_eq!(names(&images, ArtworkKind::Clearlogo), ["big.png", "small.png"]);
    assert_eq!(names(&images, ArtworkKind::Disc), ["d.png"]);
    let background = images.iter().find(|image| image.kind == ArtworkKind::Fanart).unwrap();
    assert_eq!((background.language.as_deref(), background.votes), (None, 10));
    let english = images.iter().find(|image| image.language.as_deref() == Some("en")).unwrap();
    assert_eq!((english.width, english.height), (Some(1000), Some(1426)));
    let preview = "https://assets.fanart.tv/bigpreview/movies/949/movieposter/en.jpg";
    assert_eq!(english.preview_url.as_deref(), Some(preview));

    let request = &server.requests()[0];
    assert!(request.starts_with("/movies/949 ") && request.contains("api-key: secret"), "{request}");
}

#[tokio::test]
async fn images_of_a_show_are_told_apart_by_season() {
    let server = TestServer::start(vec![Reply::ok("/tv/334824", SHOW)]);
    let fanart = FanartTv::with_url("secret", &server.url).unwrap();
    let ids = [id(Provider::Tmdb, "70523"), id(Provider::Tvdb, "334824")];
    let show = fanart.show_artwork(&ids, &german()).await.unwrap();
    assert_eq!(names(&show.artwork, ArtworkKind::Poster), ["p.jpg"]);
    assert_eq!(names(&show.artwork, ArtworkKind::Characterart), ["c.png"]);
    assert_eq!(show.seasons.iter().map(|season| season.number).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(names(&show.seasons[0].artwork, ArtworkKind::Poster), ["s1-de.jpg", "s1-en.jpg"]);
    assert_eq!(names(&show.seasons[1].artwork, ArtworkKind::Landscape), ["s2.jpg"]);
}

#[tokio::test]
async fn images_of_an_artist_come_by_likes() {
    let artist = "5b11f4ce-a62d-471e-81fc-a69a8278c7da";
    let server = TestServer::start(vec![Reply::ok(&format!("/music/{artist}"), ARTIST)]);
    let fanart = FanartTv::with_url("secret", &server.url).unwrap();
    let images = fanart.artist_artwork(&[id(Provider::MusicBrainzArtist, artist)], &german()).await.unwrap();
    assert_eq!(names(&images, ArtworkKind::Poster), ["liked.jpg", "other.jpg"]);
    assert_eq!(names(&images, ArtworkKind::Clearlogo), ["big.png", "small.png"]);
    assert_eq!(images.len(), 5, "none of its albums");
}

#[tokio::test]
async fn ids_that_do_not_help_ask_nothing() {
    let server = TestServer::start(Vec::new());
    let fanart = FanartTv::with_url("secret", &server.url).unwrap();
    let locale = german();
    assert_eq!(fanart.show_artwork(&[id(Provider::Tmdb, "1")], &locale).await, Err(ProviderError::UnsupportedId));
    assert_eq!(
        fanart.set_artwork("Heat", &[id(Provider::Imdb, "tt1")], &locale).await,
        Err(ProviderError::UnsupportedId)
    );
    let path = [id(Provider::Tmdb, "../tv/1")];
    assert_eq!(fanart.movie_artwork(&path, &locale).await, Err(ProviderError::UnsupportedId));
    assert_eq!(server.requests(), <[String; 0]>::default());
    assert_eq!(FanartTv::new(" ").err(), Some(ProviderError::MissingKey));
}

#[tokio::test]
async fn images_of_a_set_need_its_name() {
    let answer = r#"{"name":"Heat: Collection","movieposter":[{"url":"https://assets.fanart.tv/fanart/a.jpg"}]}"#;
    let server = TestServer::start(vec![Reply::ok("/movies/9", answer), Reply::ok("/movies/8", MOVIE)]);
    let fanart = FanartTv::with_url("secret", &server.url).unwrap();
    let locale = german();
    let images = fanart.set_artwork("heat collection", &[id(Provider::Tmdb, "9")], &locale).await.unwrap();
    assert_eq!(names(&images, ArtworkKind::Poster), ["a.jpg"]);
    let of_movie = fanart.set_artwork("Heat Collection", &[id(Provider::Tmdb, "8")], &locale).await;
    assert_eq!(of_movie, Err(ProviderError::NotFound));
}

#[tokio::test]
async fn a_personal_key_goes_along_with_the_project_key_and_not_into_the_url() {
    let server = TestServer::start(vec![Reply::ok("/movies/949", MOVIE)]);
    let fanart = FanartTv::with_url("project  personal", &server.url).unwrap();
    let images = fanart.movie_artwork(&[id(Provider::Tmdb, "949")], &german()).await.unwrap();
    let request = &server.requests()[0];
    assert!(request.starts_with("/movies/949 "), "{request}");
    assert!(request.contains("api-key: project") && request.contains("client-key: personal"), "{request}");
    let stored = format!("{images:?}");
    assert!(!stored.contains("project") && !stored.contains("personal"));
}
