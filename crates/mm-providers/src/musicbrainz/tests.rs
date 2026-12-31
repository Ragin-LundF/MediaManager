use mm_domain::scraped::MatchReason;
use serde_json::json;
use time::macros::date;

use super::*;
use crate::matching::albums::clear_album;
use crate::progress::listen;
use crate::provider::QueryTrack;
use crate::test_support::{Reply, TestServer, german, id};

const GROUPS: &str = include_str!("../../tests/fixtures/musicbrainz/groups.json");
const RELEASES: &str = include_str!("../../tests/fixtures/musicbrainz/releases.json");
const RELEASE: &str = include_str!("../../tests/fixtures/musicbrainz/release.json");
const ARTIST: &str = include_str!("../../tests/fixtures/musicbrainz/artist.json");
const ARTISTS: &str = include_str!("../../tests/fixtures/musicbrainz/artists.json");

const GROUP_ID: &str = "1b022e01-4da6-387b-8658-8678046e4cef";
const RELEASE_ID: &str = "006cb56d-6eff-4b7d-853f-ecd2db97f3b2";
const ARTIST_ID: &str = "5b11f4ce-a62d-471e-81fc-a69a8278c7da";
const LENGTHS: [u32; 12] = [302, 255, 219, 183, 257, 177, 143, 224, 156, 212, 196, 232];

fn server() -> TestServer {
    TestServer::start(vec![
        Reply::ok("/release-group?", GROUPS),
        Reply::ok("/release?", RELEASES),
        Reply::ok(&format!("/release/{RELEASE_ID}?"), RELEASE),
        Reply::ok(&format!("/artist/{ARTIST_ID}?"), ARTIST),
        Reply::ok("/artist?", ARTISTS),
    ])
}

fn album(title: &str, year: u16, lengths: &[u32]) -> SearchQuery {
    let track = |(number, seconds): (u32, &u32)| QueryTrack {
        disc: Some(1),
        number: Some(number),
        title: String::new(),
        seconds: Some(*seconds),
    };
    SearchQuery {
        title: title.to_owned(),
        artist: Some("nirvana".to_owned()),
        year: Some(year),
        tracks: (1..).zip(lengths).map(track).collect(),
        ..SearchQuery::default()
    }
}

#[tokio::test]
async fn the_tracks_tell_the_album_and_its_data_needs_no_further_request() {
    use MatchReason::{LengthsFit, SameArtist, SameTitle, TracksFit, YearFits};
    let server = server();
    let source = MusicBrainz::at(&server.url);
    let query = album("Nevermind (Remastered)", 2011, &LENGTHS);
    let results = source.search_albums(&query).await.unwrap();
    let clear = clear_album(&results).unwrap();
    assert_eq!(clear.id, id(Provider::MusicBrainzReleaseGroup, GROUP_ID));
    assert_eq!(clear.reasons, [SameTitle, SameArtist, YearFits, TracksFit, LengthsFit]);
    let facts = clear.music.as_ref().unwrap();
    assert_eq!((facts.artist.as_deref(), facts.tracks, facts.discs), (Some("Nirvana"), Some(12), Some(1)));

    let found = source.album(std::slice::from_ref(&clear.id), &query, &german()).await.unwrap().metadata;
    assert_eq!(server.requests().len(), 2);
    assert_eq!((found.title.as_str(), found.year), ("Nevermind (Remastered)", Some(2011)), "as on the disk");
    let ids = [id(Provider::MusicBrainzReleaseGroup, GROUP_ID), id(Provider::MusicBrainzArtist, ARTIST_ID)];
    assert_eq!(found.ids, ids, "several editions fit, so none of them is named");
    assert_eq!((found.labels.len(), found.release_date), (0, None));
}

#[tokio::test]
async fn an_album_with_other_tracks_is_left_to_the_user() {
    let server = server();
    let source = MusicBrainz::at(&server.url);
    let mut other_lengths = LENGTHS;
    (other_lengths[2], other_lengths[5]) = (300, 90);
    for (year, lengths) in [(1991, &LENGTHS[..11]), (1991, &other_lengths), (1975, &LENGTHS)] {
        let results = source.search_albums(&album("Nevermind", year, lengths)).await.unwrap();
        assert_eq!(results[0].title, "Nevermind");
        assert!(clear_album(&results).is_none(), "{year} {lengths:?}");
    }
    let without_tracks = source.search_albums(&album("Nevermind", 1991, &[])).await.unwrap();
    assert!(clear_album(&without_tracks).is_none());
}

#[tokio::test]
async fn an_album_of_an_unknown_name_is_searched_by_its_words() {
    let empty = r#"{"count":0,"release-groups":[]}"#;
    let server = TestServer::start(vec![Reply::ok("/release-group?", empty), Reply::ok("/release-group?", GROUPS)]);
    let query = SearchQuery {
        title: r#"Never "AND" (Mind)"#.to_owned(),
        artist: Some("AC/DC".to_owned()),
        ..SearchQuery::default()
    };
    assert_eq!(MusicBrainz::at(&server.url).search_albums(&query).await.unwrap().len(), 3);
    let searched: Vec<String> = server
        .targets()
        .iter()
        .map(|target| {
            let url = reqwest::Url::parse(&format!("http://x{}", target.split(' ').next().unwrap())).unwrap();
            url.query_pairs().find(|(name, _)| name == "query").unwrap().1.into_owned()
        })
        .collect();
    let exact = r#"(releasegroup:"Never \"AND\" (Mind)" OR release:"Never \"AND\" (Mind)") AND artist:"AC/DC""#;
    assert_eq!(searched, [exact, "releasegroup:(never and mind) AND artist:(ac dc)"]);
}

#[tokio::test]
async fn a_release_of_the_tags_is_taken_as_it_is() {
    let server = server();
    let source = MusicBrainz::at(&server.url);
    let release = id(Provider::MusicBrainzAlbum, RELEASE_ID);
    let ids = [release.clone(), id(Provider::MusicBrainzReleaseGroup, GROUP_ID)];
    let found = source.album(&ids, &album("Nevermind", 1999, &[]), &german()).await.unwrap();
    let metadata = &found.metadata;
    assert_eq!((metadata.year, metadata.release_date), (Some(1991), Some(date!(1991 - 09 - 24))));
    assert_eq!(metadata.labels, ["DGC Records"]);
    assert!(metadata.ids.contains(&release) && metadata.ids.contains(&id(Provider::DiscogsRelease, "1813006")));
    assert!(found.artwork[0].url.starts_with("https://coverartarchive.org/release-group/1b022e01"));

    let contradicts = [release, id(Provider::MusicBrainzReleaseGroup, "00000000-0000-0000-0000-000000000000")];
    let error = source.album(&contradicts, &SearchQuery::default(), &german()).await.err();
    assert_eq!(error, Some(ProviderError::NotFound));
    let harmful = [id(Provider::MusicBrainzAlbum, "../artist/1")];
    let error = source.album(&harmful, &SearchQuery::default(), &german()).await.err();
    assert_eq!(error, Some(ProviderError::UnsupportedId));
}

/// A group and its editions, each with a year and the lengths of its tracks.
fn group_with(title: &str, artist: &str, editions: &[(u16, &[u32])]) -> TestServer {
    let credit = json!([{"name": artist, "artist": {"id": ARTIST_ID, "name": artist, "aliases": [{"name": "Rudel"}]}}]);
    let group = json!({"id": GROUP_ID, "title": title, "first-release-date": "1999", "artist-credit": credit});
    let edition = |(year, lengths): &(u16, &[u32])| {
        let tracks: Vec<_> = lengths.iter().map(|length| json!({"title": "", "length": length * 1000})).collect();
        json!({"id": format!("r{year}"), "title": title, "date": year.to_string(), "media": [{"tracks": tracks}]})
    };
    let editions: Vec<_> = editions.iter().map(edition).collect();
    let page = json!({"release-count": editions.len(), "releases": editions}).to_string();
    TestServer::start(vec![Reply::ok("/release-group/", &group.to_string()), Reply::ok("/release?", &page)])
}

#[tokio::test]
async fn the_year_of_a_remaster_stays_with_a_match_by_id() {
    let server = group_with("Dawn", "nirvana", &[(1999, &LENGTHS), (2011, &LENGTHS)]);
    let source = MusicBrainz::at(&server.url);
    let ids = [id(Provider::MusicBrainzReleaseGroup, GROUP_ID)];
    for _ in 0..2 {
        let found = source.album(&ids, &album("Dawn", 2011, &LENGTHS), &german()).await.unwrap();
        assert_eq!((found.metadata.year, found.doubt), (Some(2011), None));
    }
    assert_eq!(server.requests().len(), 2, "the second time everything is known");
}

#[tokio::test]
async fn an_edition_is_only_certain_when_all_others_are_known_to_differ() {
    for (other, is_certain) in [(&LENGTHS[..11], true), (&[][..], false)] {
        let server = group_with("Dawn", "nirvana", &[(1999, &LENGTHS), (2011, other)]);
        let ids = [id(Provider::MusicBrainzReleaseGroup, GROUP_ID)];
        let query = album("Dawn", 1999, &LENGTHS);
        let found = MusicBrainz::at(&server.url).album(&ids, &query, &german()).await.unwrap();
        assert_eq!(found.metadata.ids.contains(&id(Provider::MusicBrainzAlbum, "r1999")), is_certain);
    }
}

#[tokio::test]
async fn only_what_contradicts_an_id_makes_it_doubtful() {
    use MatchReason::{ArtistDiffers, LengthsDiffer, SameArtist, TitleDiffers, TracksDiffer, TracksFit};
    let mut other_lengths = LENGTHS;
    (other_lengths[2], other_lengths[5]) = (300, 90);
    for (title, artist, lengths, doubt) in [
        ("Dawn", "Rudel", &LENGTHS[..], None),
        ("Dawn (Deluxe Edition)", "nirvana", &LENGTHS[..5], None),
        ("Something Else", "nirvana", &LENGTHS, None),
        ("Something Else", "nirvana", &[], None),
        ("Dawn", "Various Artists", &LENGTHS, None),
        ("Something Else", "nirvana", &LENGTHS[..5], Some(vec![TitleDiffers, SameArtist, TracksDiffer])),
        ("Something Else", "nirvana", &other_lengths, Some(vec![TitleDiffers, SameArtist, TracksFit, LengthsDiffer])),
        ("Dawn", "Wolves", &[], Some(vec![MatchReason::SameTitle, ArtistDiffers])),
    ] {
        let server = group_with("Dawn", "Nirvana", &[(1999, &LENGTHS)]);
        let query = SearchQuery { artist: Some(artist.to_owned()), year: None, ..album(title, 0, lengths) };
        let ids = [id(Provider::MusicBrainzReleaseGroup, GROUP_ID)];
        let found = MusicBrainz::at(&server.url).album(&ids, &query, &german()).await.unwrap();
        assert_eq!(found.doubt.map(|doubt| doubt.reasons), doubt, "{title} by {artist}, {} tracks", lengths.len());
    }
}

#[tokio::test]
async fn artists_of_one_name_are_told_apart_by_the_user() {
    let server = server();
    let source = MusicBrainz::at(&server.url);
    let query = SearchQuery { title: "Nirvana".to_owned(), ..SearchQuery::default() };
    let results = source.search_artists(&query).await.unwrap();
    let same: Vec<_> = results
        .iter()
        .filter(|result| result.reasons == [MatchReason::SameTitle])
        .map(|result| (result.year, result.music.as_ref().unwrap().note.clone().unwrap()))
        .collect();
    assert_eq!(
        same,
        [(Some(1987), "1980s–1990s US grunge band".to_owned()), (Some(1967), "60s band from the UK".into())]
    );

    let artist = source.artist(&[id(Provider::MusicBrainzArtist, ARTIST_ID)], &german()).await.unwrap().metadata;
    assert_eq!((artist.formed.as_deref(), artist.disbanded.as_deref()), (Some("1987"), Some("1994-04-05")));
    assert_eq!(artist.ids[1], id(Provider::DiscogsArtist, "125246"));
}

#[tokio::test]
async fn the_app_tells_nothing_about_the_user() {
    let server = server();
    MusicBrainz::at(&server.url).search_albums(&album("Nevermind", 1991, &[])).await.unwrap();
    let request = server.requests().remove(0).to_lowercase();
    let agent = request.lines().find_map(|line| line.strip_prefix("user-agent: ")).unwrap().to_owned();
    assert_eq!(agent, concat!("mediamanager/", env!("CARGO_PKG_VERSION")));
    assert!(!request.contains('@'));
}

#[tokio::test]
async fn a_busy_service_holds_back_everything() {
    let server = TestServer::start(vec![Reply::status("/artist", 503), Reply::ok("/artist", ARTIST)]);
    let source = MusicBrainz::with(&server.url, RATE, Duration::from_millis(1500));
    let begin = std::time::Instant::now();
    let ids = [id(Provider::MusicBrainzArtist, ARTIST_ID)];
    let locale = german();
    let (first, second) = tokio::join!(source.artist(&ids, &locale), source.artist(&ids, &locale));
    assert!(first.is_ok() && second.is_ok());
    assert!(begin.elapsed() >= Duration::from_millis(1500 + 1100), "the second one waits its second too");
}

/// Its limit for all users together turns requests away at random.
#[tokio::test]
async fn a_service_that_turns_many_away_still_answers() {
    let mut replies = vec![Reply::status("/artist", 503).header("Retry-After: 0"); 10];
    replies.push(Reply::ok("/artist", ARTIST));
    let server = TestServer::start(replies);
    let ids = [id(Provider::MusicBrainzArtist, ARTIST_ID)];
    assert!(MusicBrainz::at(&server.url).artist(&ids, &german()).await.is_ok());
    assert_eq!(server.requests().len(), 11);
}

#[test]
fn the_albums_are_told_before_their_tracks_are_compared() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(async { server() });
    let steps = Arc::new(Mutex::new(Vec::new()));
    let listener = Arc::clone(&steps);
    let source = MusicBrainz::at(&server.url);
    let answer = listen(Arc::new(move |step| listener.lock().unwrap().push(step)), || {
        runtime.block_on(source.search_albums(&album("Nevermind", 1991, &LENGTHS)))
    });
    let steps = steps.lock().unwrap();
    let [SearchStep::Results(early), SearchStep::Comparing(_), ..] = &steps[..] else { panic!("{steps:?}") };
    assert!(early[0].music.as_ref().unwrap().tracks.is_none());
    let answer = answer.unwrap();
    assert_eq!((&early[0].id, early.len()), (&answer[0].id, answer.len()));
}
