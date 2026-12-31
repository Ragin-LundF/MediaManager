use super::*;
use crate::matching::albums::clear_album;
use crate::test_support::{Reply, TestServer, german};

const SEARCH: &str = include_str!("../../tests/fixtures/discogs/search.json");
const RELEASE: &str = include_str!("../../tests/fixtures/discogs/release.json");
const ARTIST: &str = include_str!("../../tests/fixtures/discogs/artist.json");

fn query(title: &str) -> SearchQuery {
    SearchQuery {
        title: title.to_owned(),
        artist: Some("Foxes".to_owned()),
        year: Some(1999),
        ..SearchQuery::default()
    }
}

#[tokio::test]
async fn a_search_brings_albums_but_no_clear_one() {
    let server = TestServer::start(vec![Reply::ok("/database/search?type=master", SEARCH)]);
    let discogs = Discogs::at(" secret ", &server.url).unwrap();
    let found = discogs.search_albums(&query("Dawn (Remastered)")).await.unwrap();
    let first = &found[0];
    assert_eq!((first.title.as_str(), first.year, &first.id), ("Dawn", Some(1999), &id(Provider::DiscogsMaster, 11)));
    assert_eq!(first.music.as_ref().unwrap().artist.as_deref(), Some("Foxes"));
    assert_eq!(clear_album(&found), None);
    let request = &server.requests()[0];
    assert!(
        request.contains("release_title=Dawn&artist=Foxes ") && request.contains("Discogs token=secret"),
        "{request}"
    );
}

#[tokio::test]
async fn an_album_without_a_master_is_found_as_a_release() {
    let empty = r#"{"results": []}"#;
    let replies =
        vec![Reply::ok("/database/search?type=master", empty), Reply::ok("/database/search?type=rel", SEARCH)];
    let server = TestServer::start(replies);
    let found = Discogs::at("secret", &server.url).unwrap().search_albums(&query("Dawn")).await.unwrap();
    assert_eq!(found[0].id, id(Provider::DiscogsRelease, 11));
}

#[tokio::test]
async fn a_release_has_labels_and_styles_but_no_images() {
    let server = TestServer::start(vec![Reply::ok("/releases/501", RELEASE)]);
    let discogs = Discogs::at("secret", &server.url).unwrap();
    let ids = [id(Provider::DiscogsMaster, 11), id(Provider::DiscogsRelease, 501)];
    let album = discogs.album(&ids, &SearchQuery::default(), &german()).await.unwrap();
    assert_eq!((album.metadata.labels, album.metadata.year), (vec!["Den Records".to_owned()], Some(1999)));
    assert_eq!(album.metadata.styles, ["Folk Rock", "Indie Rock"]);
    assert_eq!(album.metadata.ids, [ids[1].clone(), ids[0].clone()]);
    assert_eq!(album.artwork, []);
    assert_eq!(album.edition.as_deref(), Some("2× CD, Album, Limited Edition, Digipak + DVD, DVD-Video"));
}

#[tokio::test]
async fn a_profile_becomes_plain_text() {
    let server = TestServer::start(vec![Reply::ok("/artists/7", ARTIST)]);
    let discogs = Discogs::at("secret", &server.url).unwrap();
    let artist = discogs.artist(&[id(Provider::DiscogsArtist, 7)], &german()).await.unwrap();
    assert_eq!(artist.metadata.name, "Foxes");
    let text = "Foxes left Wolves in 1990 and signed with Den Records.\nSee their page and . They [howl].";
    assert_eq!(artist.metadata.biography.as_deref(), Some(text));
    let other = ScrapeLocale { fallback_language: "de".to_owned(), ..german() };
    let artist = discogs.artist(&[id(Provider::DiscogsArtist, 7)], &other).await.unwrap();
    assert_eq!(artist.metadata.biography, None, "it is English");
}

#[tokio::test]
async fn without_a_token_nothing_is_asked() {
    assert_eq!(Discogs::new(" ").err(), Some(ProviderError::MissingKey));
    let server = TestServer::start(Vec::new());
    let discogs = Discogs::at("secret", &server.url).unwrap();
    let path = ExternalId { provider: Provider::DiscogsRelease, value: "../artists/1".to_owned() };
    let answer = discogs.album(&[path], &SearchQuery::default(), &german()).await;
    assert_eq!(answer, Err(ProviderError::UnsupportedId));
    assert_eq!(server.requests(), <[String; 0]>::default());
}
