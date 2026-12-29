//! `album.nfo` and `artist.nfo` as Jellyfin writes them.
#![allow(clippy::unwrap_used, reason = "the lint's test exemption misses helpers")]

mod common;

use common::all_servers;
use mm_domain::metadata::{ExternalId, Provider};
use mm_nfo::NfoError;
use mm_nfo::music::{TrackNfo, read_album, read_artist, write_album, write_artist};

const ALBUM: &str = r#"<?xml version="1.0" encoding="utf-8" standalone="yes"?>
<album>
  <review>Loud &amp; fast.</review>
  <outline />
  <lockdata>false</lockdata>
  <dateadded>2026-01-02 10:00:00</dateadded>
  <title>Long Night (Disc 1)</title>
  <rating>8.5</rating>
  <year>2003</year>
  <premiered>2003-11-24</premiered>
  <releasedate>2003-11-24</releasedate>
  <runtime>93</runtime>
  <genre>Rock</genre>
  <genre>Metal</genre>
  <studio>Den Records</studio>
  <uniqueid type="other">7</uniqueid>
  <musicbrainzalbumid>11111111-2222-3333-4444-555555555555</musicbrainzalbumid>
  <audiodbartistid>112233</audiodbartistid>
  <art>
    <poster>/music/folder.jpg</poster>
  </art>
  <artist>The Foxes</artist>
  <albumartist>The Foxes</albumartist>
  <track>
    <position>1</position>
    <title>One</title>
    <duration>04:12</duration>
    <mood>dark</mood>
  </track>
  <track>
    <position>1</position>
    <title>Two</title>
    <duration>1:04:12</duration>
  </track>
</album>"#;

#[test]
fn an_album_survives_a_round_trip() {
    let mut nfo = read_album(ALBUM.as_bytes()).unwrap().nfo;
    let album = &nfo.metadata;
    assert_eq!((album.title.as_str(), album.year), ("Long Night (Disc 1)", Some(2003)));
    assert_eq!((album.genres.len(), album.labels[0].as_str(), album.ratings[0].value), (2, "Den Records", 8.5));
    let id = |provider: Provider, value: &str| ExternalId { provider, value: value.to_owned() };
    let ids =
        [id(Provider::MusicBrainzAlbum, "11111111-2222-3333-4444-555555555555"), id(Provider::AudioDbArtist, "112233")];
    assert_eq!(album.ids, ids);
    assert_eq!(nfo.tracks.iter().map(|track| track.duration_seconds).collect::<Vec<_>>(), [Some(252), Some(3852)]);
    assert!(!nfo.locked);

    nfo.metadata.title = "Long Night".to_owned();
    nfo.metadata.review = None;
    nfo.tracks
        .insert(0, TrackNfo { disc: Some(2), position: Some(1), title: "New".to_owned(), duration_seconds: None });
    let written = write_album(&nfo, Some(ALBUM.as_bytes()), &all_servers()).unwrap();
    for kept in [
        "<title>Long Night</title>",
        "<runtime>93</runtime>",
        "<dateadded>2026-01-02 10:00:00</dateadded>",
        r#"<uniqueid type="other">7</uniqueid>"#,
        "<poster>/music/folder.jpg</poster>",
        "<title>One</title>\n    <duration>04:12</duration>\n    <mood>dark</mood>",
    ] {
        assert!(written.contains(kept), "{kept}\nis missing in\n{written}");
    }
    assert!(!written.contains("review"));
    let again = read_album(written.as_bytes()).unwrap().nfo;
    assert_eq!(write_album(&again, Some(written.as_bytes()), &all_servers()).unwrap(), written);
}

#[test]
fn an_artist_survives_a_round_trip() {
    let existing = "<artist><title>The Foxes</title><biography>From the den.</biography><formed>1988</formed>
        <musicbrainzartistid>a-b</musicbrainzartistid><instruments>drums</instruments><overview>mine</overview>
        <album><title>Long Night</title><year>2003</year></album><album><title>Dawn</title></album>
        <lockdata>true</lockdata></artist>";
    let mut nfo = read_artist(existing.as_bytes()).unwrap().nfo;
    assert_eq!(nfo.metadata.name, "The Foxes");
    assert_eq!(nfo.metadata.formed.as_deref(), Some("1988"));
    assert_eq!(nfo.albums, [("Long Night".to_owned(), Some(2003)), ("Dawn".to_owned(), None)]);
    assert!(nfo.locked);

    nfo.metadata.disbanded = Some("1999".to_owned());
    let written = write_artist(&nfo, Some(existing.as_bytes()), &all_servers()).unwrap();
    assert!(written.contains("<instruments>drums</instruments>") && written.contains("<overview>mine</overview>"));
    assert_eq!(read_artist(written.as_bytes()).unwrap().nfo, nfo);
}

#[test]
fn files_of_another_kind_are_refused() {
    assert!(matches!(read_album(b"<artist><title>A</title></artist>"), Err(NfoError::WrongRoot(_))));
    assert!(matches!(read_artist(b"see https://www.imdb.com/title/tt0499549/"), Err(NfoError::NotAnNfo)));
}
