use mm_domain::scraped::MatchReason;

use super::*;
use crate::matching::albums::clear_album;
use crate::test_support::{Reply, TestServer, german, id};

const ALBUM: &str = include_str!("../../tests/fixtures/theaudiodb/album.json");
const ARTIST: &str = include_str!("../../tests/fixtures/theaudiodb/artist.json");
const GROUP_ID: &str = "1b022e01-4da6-387b-8658-8678046e4cef";
const ARTIST_ID: &str = "5b11f4ce-a62d-471e-81fc-a69a8278c7da";

fn server(answer: &str) -> (TestServer, TheAudioDb) {
    let server = TestServer::start(vec![Reply::ok("/123/", answer)]);
    let source = TheAudioDb::at(None, &server.url).unwrap();
    (server, source)
}

fn kinds(images: &[ArtworkCandidate]) -> Vec<ArtworkKind> {
    images.iter().map(|image| image.kind).collect()
}

#[tokio::test]
async fn an_album_is_found_by_the_id_of_musicbrainz() {
    let (server, source) = server(ALBUM);
    let ids = [id(Provider::MusicBrainzReleaseGroup, GROUP_ID)];
    let album = source.album(&ids, &SearchQuery::default(), &german()).await.unwrap();
    let metadata = &album.metadata;
    assert_eq!((metadata.title.as_str(), metadata.year), ("Nevermind", Some(1991)));
    assert_eq!(
        (&metadata.genres[..], &metadata.styles[..]),
        (&["Grunge".to_owned()][..], &["Rock/Pop".to_owned()][..])
    );
    assert!(metadata.review.as_deref().unwrap().starts_with("Nevermind is"), "there is no German text");
    assert_eq!((metadata.ratings[0].value, metadata.ratings[0].max, metadata.ratings[0].votes), (9.3, 10.0, 8));
    assert!(metadata.ids.contains(&id(Provider::AudioDbAlbum, "2110839")));
    assert_eq!(kinds(&album.artwork), [ArtworkKind::Poster, ArtworkKind::Disc]);
    assert!(server.requests()[0].starts_with(&format!("/123/album-mb.php?i={GROUP_ID} ")));
}

#[tokio::test]
async fn an_artist_comes_with_the_text_in_the_language_of_the_library() {
    let (server, source) = server(ARTIST);
    let ids = [id(Provider::MusicBrainzArtist, ARTIST_ID), id(Provider::AudioDbArtist, "111319")];
    let artist = source.artist(&ids, &german()).await.unwrap();
    assert!(artist.metadata.biography.as_deref().unwrap().starts_with("Der Verantwortliche"));
    assert_eq!((artist.metadata.formed.as_deref(), artist.metadata.disbanded.as_deref()), (Some("1988"), Some("1994")));
    assert_eq!(kinds(&artist.artwork)[..3], [ArtworkKind::Poster, ArtworkKind::Fanart, ArtworkKind::Fanart]);
    assert!(server.requests()[0].starts_with("/123/artist.php?i=111319 "), "its own id is the better one");
}

#[tokio::test]
async fn a_search_never_decides_by_itself() {
    let (_server, source) = server(ALBUM);
    let query = SearchQuery {
        title: "Nevermind (Deluxe Edition)".to_owned(),
        artist: Some("Nirvana".to_owned()),
        year: Some(1991),
        ..SearchQuery::default()
    };
    let found = source.search_albums(&query).await.unwrap();
    assert_eq!(found[0].id, id(Provider::AudioDbAlbum, "2110839"));
    assert!(found[0].reasons.contains(&MatchReason::SameArtist), "{:?}", found[0].reasons);
    assert_eq!(clear_album(&found), None);
}

#[tokio::test]
async fn nothing_found_is_no_error_in_a_search_but_one_for_an_id() {
    let (server, source) = server(r#"{"album": null}"#);
    let query = SearchQuery { title: "Gone".to_owned(), artist: Some("Foxes".to_owned()), ..SearchQuery::default() };
    assert_eq!(source.search_albums(&query).await, Ok(Vec::new()));
    let ids = [id(Provider::AudioDbAlbum, "1")];
    assert_eq!(source.album(&ids, &query, &german()).await, Err(ProviderError::NotFound));
    let foreign = [id(Provider::Tmdb, "1")];
    assert_eq!(source.album(&foreign, &query, &german()).await, Err(ProviderError::UnsupportedId));
    assert_eq!(server.requests().len(), 2);
}

#[tokio::test]
async fn an_own_key_replaces_the_free_one() {
    let server = TestServer::start(vec![Reply::ok("/own/search.php", ARTIST)]);
    let source = TheAudioDb::at(Some(" own "), &server.url).unwrap();
    let query = SearchQuery { title: "nirvana".to_owned(), ..SearchQuery::default() };
    let found = source.search_artists(&query).await.unwrap();
    assert_eq!((found[0].title.as_str(), found[0].year), ("Nirvana", Some(1988)));
    let wrong = TheAudioDb::at(Some("wrong"), &server.url).unwrap();
    assert_eq!(wrong.search_artists(&query).await, Err(ProviderError::RejectedKey));
    assert_eq!(TheAudioDb::at(Some("../x"), &server.url).err(), Some(ProviderError::RejectedKey));
}
