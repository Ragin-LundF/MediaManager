//! Albums and artists are found by the services, or by the user when that is not certain.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

#[path = "../../mm-probe/tests/common/audio.rs"]
#[allow(dead_code, reason = "only one format is needed")]
mod audio;
mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::test_server::{Reply, TestServer};
use common::world::{id, movie, picture};
use common::{Fixture, fixture, wait};
use mm_app::{Error, Files, ScrapeOptions, SearchQuery, SearchStep};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::{ErrorCode, JobKind, JobState};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockableField;
use mm_domain::metadata::Provider;
use mm_domain::music::{Album, Artist};
use mm_domain::rows::{AlbumRow, AttentionFlag};
use mm_domain::scraped::{MatchReason, ScrapedShow, SearchResult};
use serde_json::{Value, json};

const DAWN: &str = "10000000-0000-0000-0000-000000000001";
const DUSK: &str = "10000000-0000-0000-0000-000000000002";
const FOXES: &str = "20000000-0000-0000-0000-000000000001";
const RELEASE: &str = "30000000-0000-0000-0000-000000000001";

/// Titles of the tracks, on disk and at the services.
const SONGS: [&str; 7] = ["Sunrise", "Bramble", "Den of Thieves", "Moonlit", "Vixen", "Hollow", "Russet"];

fn credit() -> Value {
    json!([{"name": "Foxes", "joinphrase": "", "artist": {"id": FOXES, "name": "Foxes", "sort-name": "Foxes"}}])
}

fn group(id: &str, title: &str) -> Value {
    json!({"id": id, "title": title, "first-release-date": "1999-03-01", "primary-type": "Album",
        "artist-credit": credit()})
}

fn found(groups: &[Value]) -> String {
    json!({"count": groups.len(), "release-groups": groups}).to_string()
}

fn release(lengths: &[u32]) -> String {
    let tracks: Vec<Value> =
        lengths.iter().zip(SONGS).map(|(seconds, title)| json!({"title": title, "length": seconds * 1000})).collect();
    let release = json!({"id": RELEASE, "title": "Dawn", "date": "1999-03-01",
        "label-info": [{"label": {"name": "Den Records"}}], "media": [{"tracks": tracks}]});
    json!({"release-count": 1, "releases": [release]}).to_string()
}

fn artist() -> String {
    json!({"id": FOXES, "name": "Foxes", "sort-name": "Foxes, The", "type": "Group",
        "life-span": {"begin": "1990", "end": null}})
    .to_string()
}

/// `MusicBrainz` with the album "Dawn" of three tracks.
fn dawn() -> Vec<Reply> {
    vec![
        Reply::ok("/release-group?", &found(&[group(DAWN, "Dawn")])),
        Reply::ok("/release?", &release(&[200, 210, 220])),
        Reply::ok(&format!("/release-group/{DAWN}"), &group(DAWN, "Dawn").to_string()),
        Reply::ok(&format!("/artist/{FOXES}"), &artist()),
        Reply::ok("/artist?", &json!({"artists": [{"id": FOXES, "name": "Foxes"}]}).to_string()),
    ]
}

/// An album of which nobody entered an edition.
fn dusk() -> Vec<Reply> {
    let none = json!({"release-count": 0, "releases": []}).to_string();
    vec![
        Reply::ok(&format!("/release?fmt=json&release-group={DUSK}"), &none),
        Reply::ok(&format!("/release-group/{DUSK}"), &group(DUSK, "Dusk").to_string()),
    ]
}

struct Music {
    fixture: Fixture,
    library: LibraryId,
    server: TestServer,
}

impl Music {
    /// Albums of the artist "Foxes" with tracks of 200, 210, … seconds.
    fn new(replies: Vec<Reply>, albums: &[(&str, u32)]) -> Self {
        let (fixture, server) = (fixture(), TestServer::start(replies));
        fixture.world.set_music(&server.url);
        let library = fixture.add_library("Music", LibraryKind::Music);
        let music = Self { fixture, library, server };
        for (title, tracks) in albums {
            music.write(title, *tracks, &[]);
        }
        music.fixture.scan(library);
        music
    }

    fn write(&self, title: &str, tracks: u32, more: &[(&str, &str)]) {
        self.write_by("Foxes", title, tracks, more);
    }

    fn write_by(&self, artist: &str, title: &str, tracks: u32, more: &[(&str, &str)]) {
        for (number, song) in (1..=tracks).zip(SONGS) {
            let text = number.to_string();
            let mut tags = vec![
                ("ARTIST", artist),
                ("ALBUM", title),
                ("TRACKNUMBER", &text),
                ("GENRE", "Howling"),
                ("TITLE", song),
            ];
            tags.extend(more);
            let content = audio::flac(&tags, 190 + number * 10);
            self.fixture.write_bytes(&format!("Music/{artist}/{title}/{number}.flac"), &content);
        }
    }

    fn row(&self, title: &str) -> AlbumRow {
        let rows = wait(self.fixture.app.albums(Some(self.library))).unwrap();
        rows.into_iter().find(|row| row.title == title).unwrap()
    }

    fn item(&self, title: &str) -> ItemRef {
        ItemRef::Album(self.row(title).id)
    }

    fn album(&self, title: &str) -> Album {
        wait(self.fixture.app.album(self.row(title).id)).unwrap().unwrap().0
    }

    fn artist(&self) -> Artist {
        let row = wait(self.fixture.app.artists(Some(self.library))).unwrap().remove(0);
        self.fixture.store().artist(row.id).unwrap().unwrap()
    }

    fn start(&self, items: Vec<ItemRef>) -> mm_domain::ids::JobId {
        self.fixture.app.start_scrape(self.library, items, ScrapeOptions::default(), Files::Write)
    }

    fn find(&self, items: Vec<ItemRef>) -> Vec<(String, ErrorCode)> {
        self.fixture.finish(self.start(items))
    }

    fn pick(&self, item: ItemRef, provider: Provider, value: &str) -> mm_app::Result<Vec<mm_domain::jobs::ItemError>> {
        let options = ScrapeOptions::default();
        wait(self.fixture.app.apply_match(item, id(provider, value), options, Files::AppOnly))
    }

    fn waiting(&self) -> usize {
        self.fixture.store().waiting_matches().unwrap().len()
    }

    fn change(&self, title: &str, change: impl FnOnce(&mut Album)) {
        let store = self.fixture.store();
        let mut album = self.album(title);
        change(&mut album);
        let tracks = store.tracks(album.id).unwrap();
        store.save_albums(&[(album, tracks)]).unwrap();
    }
}

fn is_unclear(row: &AlbumRow) -> bool {
    row.attention.contains(&AttentionFlag::NeedsReview) && row.attention.contains(&AttentionFlag::Unidentified)
}

#[test]
fn an_album_tells_who_its_artist_is_and_no_file_changes() {
    let music = Music::new(dawn(), &[("Dawn", 3)]);
    let before: Vec<_> = music.fixture.files("Music");
    let artist = ItemRef::Artist(music.artist().id);
    assert_eq!(music.find(vec![artist]), []);

    let album = music.album("Dawn").metadata;
    assert_eq!(
        (album.year, album.labels, album.genres),
        (Some(1999), vec!["Den Records".into()], vec!["Howling".into()])
    );
    assert!(album.ids.contains(&id(Provider::MusicBrainzReleaseGroup, DAWN)));
    assert!(album.ids.contains(&id(Provider::MusicBrainzAlbum, RELEASE)), "its only edition fits");
    let artist = music.artist().metadata;
    assert_eq!((artist.sort_name.as_deref(), artist.formed.as_deref()), (Some("Foxes, The"), Some("1990")));
    assert_eq!(artist.ids, [id(Provider::MusicBrainzArtist, FOXES)]);
    assert_eq!(music.server.requests().len(), 3);
    assert_eq!((music.fixture.files("Music"), music.waiting()), (before, 0));

    // A scan leaves it all as it is.
    music.fixture.scan(music.library);
    assert_eq!(music.album("Dawn").metadata.year, Some(1999));
    assert_eq!(music.artist().metadata, artist);
}

#[test]
fn an_unclear_album_waits_for_the_user_who_can_take_the_choice_back() {
    let music = Music::new(dawn(), &[("Dawn", 2)]);
    let item = music.item("Dawn");
    let before = music.album("Dawn");
    assert_eq!(music.find(vec![item]), [("Dawn".to_owned(), ErrorCode::NoMatch)]);
    assert_eq!(music.album("Dawn"), before);
    assert!(is_unclear(&music.row("Dawn")));

    let asked = music.server.requests().len();
    let suggested = wait(music.fixture.app.suggestions(item)).unwrap();
    assert_eq!(music.server.requests().len(), asked, "the job kept what it found");
    assert_eq!(suggested[0].music.as_ref().unwrap().tracks, Some(3));

    music.pick(item, Provider::MusicBrainzReleaseGroup, DAWN).unwrap();
    assert!(!music.row("Dawn").attention.contains(&AttentionFlag::Unidentified));
    assert!(!music.row("Dawn").attention.contains(&AttentionFlag::NeedsReview));
    wait(music.fixture.app.undo_match(item, Files::AppOnly)).unwrap();
    assert_eq!(music.album("Dawn"), before);
    assert!(is_unclear(&music.row("Dawn")));
}

#[test]
fn albums_of_one_name_are_not_told_apart_by_chance() {
    let two = found(&[group(DAWN, "Dawn"), group(DUSK, "Dawn")]);
    let mut replies = dawn();
    replies[0] = Reply::ok("/release-group?", &two);
    let music = Music::new(replies, &[("Dawn", 3)]);
    assert_eq!(music.find(vec![music.item("Dawn")]), [("Dawn".to_owned(), ErrorCode::NoMatch)]);
}

#[test]
fn a_folder_with_tracks_of_several_albums_is_left_to_the_user() {
    let music = Music::new(dawn(), &[]);
    music.write("Dawn", 3, &[("MUSICBRAINZ_RELEASEGROUPID", DAWN)]);
    let tags = [("ARTIST", "Foxes"), ("ALBUM", "Dusk"), ("TRACKNUMBER", "3")];
    music.fixture.write_bytes("Music/Foxes/Dawn/3.flac", &audio::flac(&tags, 220));
    music.fixture.scan(music.library);
    assert_eq!(music.find(vec![music.item("Dawn")]), [("Dawn".to_owned(), ErrorCode::NoMatch)]);
    let ids = music.album("Dawn").metadata.ids;
    assert!(!ids.iter().any(|id| id.provider == Provider::MusicBrainzArtist), "nothing was taken over: {ids:?}");
}

#[test]
fn what_the_user_protected_stays() {
    let music = Music::new(dawn(), &[("Dawn", 3), ("Dusk", 3)]);
    music.change("Dawn", |album| {
        album.metadata.labels = vec!["Mine".to_owned()];
        album.locked.fields.insert(LockableField::Studios);
        album.locked.fields.insert(LockableField::ReleaseDate);
    });
    music.change("Dusk", |album| album.locked.all = true);
    assert_eq!(music.find(vec![music.item("Dawn"), music.item("Dusk")]), []);
    let album = music.album("Dawn").metadata;
    assert_eq!((album.labels, album.year), (vec!["Mine".to_owned()], None));
    assert!(album.ids.contains(&id(Provider::MusicBrainzReleaseGroup, DAWN)));
    assert_eq!(music.album("Dusk").metadata.ids, []);
    let refused = music.pick(music.item("Dusk"), Provider::MusicBrainzReleaseGroup, DAWN);
    assert!(matches!(refused, Err(Error::Locked)));
}

#[test]
fn an_edit_during_the_request_wins() {
    let mut replies = dawn();
    replies[1] = replies[1].clone().after(Duration::from_millis(400));
    let music = Music::new(replies, &[("Dawn", 3)]);
    let job = music.start(vec![music.item("Dawn")]);
    while music.server.requests().len() < 2 {
        std::thread::sleep(Duration::from_millis(1));
    }
    music.change("Dawn", |album| album.metadata.title = "My Dawn".to_owned());
    assert_eq!(music.fixture.finish(job), [("Dawn".to_owned(), ErrorCode::ChangedMeanwhile)]);
    assert_eq!(music.album("My Dawn").metadata.ids, []);
}

#[test]
fn matches_go_on_after_a_restart_but_not_after_a_cancel() {
    let slow = Reply::ok("/release-group?", &found(&[])).after(Duration::from_millis(300));
    let music = Music::new(vec![slow], &[("Dawn", 3), ("Dusk", 3), ("Noon", 3), ("Night", 3), ("Eve", 3)]);
    let titles = ["Dawn", "Dusk", "Noon", "Night", "Eve"];
    let items = || titles.iter().map(|title| music.item(title)).collect::<Vec<_>>();
    let is_asked = |music: &Music| {
        while music.server.requests().is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    let (job, later) = (music.start(items()), music.start(items()));
    is_asked(&music);
    let left = music.fixture.app.jobs()[0..].iter().find(|status| status.progress.id == job).unwrap().progress.clone();
    assert!(left.seconds_left.is_some_and(|seconds| seconds > 5), "{left:?}");
    music.fixture.app.cancel_job(later);
    music.fixture.app.cancel_job(job);
    assert_eq!(music.fixture.end_of(job), JobState::Cancelled);
    assert_eq!(music.waiting(), 0);

    music.start(vec![music.item("Dawn"), music.item("Dusk")]);
    music.start(vec![music.item("Eve")]);
    let Music { fixture, library, server } = music;
    let music = Music { fixture: fixture.reopen(), library, server };
    assert_eq!(music.waiting(), 3, "also the job that had not begun");
    let server = TestServer::start(dawn());
    music.fixture.world.set_music(&server.url);
    wait(music.fixture.app.resume_matches()).unwrap();
    let job = music.fixture.app.jobs().last().unwrap().progress.clone();
    assert_eq!(job.kind, JobKind::MatchMusic);
    music.fixture.finish(job.id);
    assert!(music.album("Dawn").metadata.ids.contains(&id(Provider::MusicBrainzReleaseGroup, DAWN)));
    assert_eq!(music.waiting(), 0);
}

#[test]
fn a_broken_service_is_asked_again_for_what_it_did_not_answer() {
    let mut replies = vec![Reply::status("/release-group?", 500); 12];
    replies.extend(dawn());
    let music = Music::new(replies, &[("Dawn", 3)]);
    let job = music.start(vec![music.item("Dawn")]);
    assert_eq!(music.fixture.finish(job), [("Dawn".to_owned(), ErrorCode::Network)]);
    assert_eq!(music.waiting(), 1);
    let again = music.fixture.app.retry_job(job, Files::AppOnly).unwrap();
    assert_eq!(music.fixture.finish(again), []);
    assert!(music.row("Dawn").attention.iter().all(|flag| *flag != AttentionFlag::Unidentified));
}

#[test]
fn a_search_tells_what_it_does() {
    let mut replies = vec![Reply::status("/release-group?", 503)];
    replies.extend(dawn());
    let music = Music::new(replies, &[("Dawn", 3)]);
    let steps = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&steps);
    let listener = Arc::new(move |step| heard.lock().unwrap().push(step));
    let found = wait(music.fixture.app.suggestions_with(music.item("Dawn"), listener)).unwrap();
    assert_eq!(found.len(), 1);
    let searching = SearchStep::Searching(Provider::MusicBrainz);
    let expected = [
        searching.clone(),
        searching,
        SearchStep::Pausing,
        SearchStep::Resumed,
        SearchStep::Comparing(1),
        SearchStep::Found(1),
    ];
    let mut steps = steps.lock().unwrap();
    let SearchStep::Results(early) = steps.remove(4) else { panic!("{steps:?}") };
    assert_eq!((&early[0].id, early[0].music.as_ref().unwrap().tracks), (&found[0].id, None), "before the comparison");
    assert_eq!(*steps, expected);
}

#[test]
fn movies_and_scans_do_not_wait_for_music() {
    let replies = vec![Reply::ok("/release-group?", &found(&[])).after(Duration::from_secs(5))];
    let music = Music::new(replies, &[("Dawn", 3)]);
    let fixture = &music.fixture;
    let job = music.start(vec![music.item("Dawn")]);
    fixture.add_key("tmdb");
    fixture.world.add_movie(movie("949", "Heat", 1995));
    fixture.write("Movies/Heat (1995)/Heat.mkv", "x");
    let movies = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(movies);
    fixture.scan(music.library);
    let heat = ItemRef::Movie(fixture.movie(movies, "Heat").id);
    let match_movies = fixture.app.start_scrape(movies, vec![heat], ScrapeOptions::default(), Files::AppOnly);
    assert_eq!(fixture.end_of(match_movies), JobState::Done);
    let status = fixture.app.jobs().into_iter().find(|status| status.progress.id == job).unwrap();
    assert_eq!(status.progress.state, JobState::Running);
    fixture.app.cancel_job(job);
    assert_eq!(fixture.end_of(job), JobState::Cancelled);
}

#[test]
fn the_user_can_paste_a_link_and_search_other_words() {
    let replies = [dusk(), dawn()].concat();
    let music = Music::new(replies, &[("Dawn", 3)]);
    let search = |title: &str| {
        let query = SearchQuery { title: title.to_owned(), artist: Some("Foxes".to_owned()), ..SearchQuery::default() };
        wait(music.fixture.app.search(music.item("Dawn"), query)).unwrap()
    };
    let linked = search(&format!("https://musicbrainz.org/release-group/{DUSK}"));
    assert_eq!((linked.len(), linked[0].title.as_str(), linked[0].year), (1, "Dusk", Some(1999)));
    let typed = search("Dawn");
    assert_eq!(typed[0].music.as_ref().unwrap().tracks, Some(3), "compared with the tracks of the album");
    // The name of an artist alone never decides.
    let artist = ItemRef::Artist(music.artist().id);
    assert_eq!(wait(music.fixture.app.suggestions(artist)).unwrap().len(), 1);
    music.pick(artist, Provider::MusicBrainzArtist, FOXES).unwrap();
    assert_eq!(music.artist().metadata.formed.as_deref(), Some("1990"));
}

fn audio_db() -> Vec<Reply> {
    let album = json!([{"idAlbum": "77", "idArtist": "7", "strAlbum": "Dawn (Wrong Name)", "strArtist": "Foxes",
        "intYearReleased": "2005", "strGenre": "Folk", "strLabel": "Other Records", "strMusicBrainzID": DAWN, "strDiscogsID": "11",
        "strDescription": "Songs of the morning.", "intScore": "8.5", "intScoreVotes": "4"}]);
    let artist = json!([{"idArtist": "7", "strArtist": "Foxes", "strBiography": "They howl.", "strMusicBrainzID": FOXES,
        "strArtistThumb": "https://images.test/foxes.jpg"}]);
    vec![
        Reply::ok("/123/album-mb.php", &json!({"album": album}).to_string()),
        Reply::ok("/123/artist-mb.php", &json!({"artists": artist}).to_string()),
        Reply::ok("/123/artist.php", &json!({"artists": artist}).to_string()),
        Reply::ok("/123/", r#"{"album": null}"#),
    ]
}

#[test]
fn a_second_source_only_fills_what_the_first_left_empty() {
    let music = Music::new(dawn(), &[("Dawn", 3)]);
    let more = TestServer::start(audio_db());
    music.fixture.world.set_audio_db(&more.url);
    assert_eq!(music.find(vec![music.item("Dawn"), ItemRef::Artist(music.artist().id)]), []);
    let album = music.album("Dawn").metadata;
    assert_eq!(
        (album.title.as_str(), album.year, &album.labels[..]),
        ("Dawn", Some(1999), &["Den Records".into()][..])
    );
    assert_eq!(album.review.as_deref(), Some("Songs of the morning."));
    assert_eq!(album.genres, ["Folk"]);
    assert!(
        album.ids.contains(&id(Provider::AudioDbAlbum, "77"))
            && album.ids.contains(&id(Provider::MusicBrainzAlbum, RELEASE))
    );
    assert_eq!(music.artist().metadata.biography.as_deref(), Some("They howl."));
}

#[test]
fn a_source_that_fails_does_not_stop_the_match() {
    let music = Music::new(dawn(), &[("Dawn", 3)]);
    let broken = TestServer::start(Vec::new());
    music.fixture.world.set_audio_db(&broken.url);
    let problems = music.find(vec![music.item("Dawn")]);
    assert_eq!(problems, [("TheAudioDB".to_owned(), ErrorCode::Unauthorized)]);
    assert!(music.album("Dawn").metadata.ids.contains(&id(Provider::MusicBrainzReleaseGroup, DAWN)));
    assert_eq!(music.waiting(), 0);
}

#[test]
fn artists_of_one_name_are_told_apart_by_their_pictures() {
    let music = Music::new(dawn(), &[("Dawn", 3)]);
    let more = TestServer::start(audio_db());
    music.fixture.world.set_audio_db(&more.url);
    let artist = ItemRef::Artist(music.artist().id);
    let found = wait(music.fixture.app.suggestions(artist)).unwrap();
    assert_eq!(found[0].poster_url.as_deref(), Some("https://images.test/foxes.jpg"));
    let asked = more.requests().len();
    assert_eq!(wait(music.fixture.app.suggestions(artist)).unwrap(), found);
    assert_eq!(more.requests().len(), asked, "once is enough");

    music.fixture.add_key("fanarttv");
    let images = vec![picture(ArtworkKind::Poster, "https://images.test/liked.jpg")];
    music.fixture.world.set_fanart(ScrapedShow { artwork: images, ..ScrapedShow::default() });
    let query = SearchQuery { title: "Foxes".to_owned(), ..SearchQuery::default() };
    let found = wait(music.fixture.app.search(artist, query)).unwrap();
    assert_eq!(found[0].poster_url.as_deref(), Some("https://images.test/liked.jpg"));
}

#[test]
fn covers_and_pictures_come_for_what_was_identified() {
    let music = Music::new(dawn(), &[("Dawn", 3), ("Dusk", 1)]);
    let more = TestServer::start(audio_db());
    music.fixture.world.set_audio_db(&more.url);
    let artist = ItemRef::Artist(music.artist().id);
    let unknown = wait(music.fixture.app.artwork_candidates(music.item("Dawn")));
    assert!(matches!(unknown, Err(Error::NoMatch)));
    let not_dusk = [("Dusk".to_owned(), ErrorCode::NoMatch)];
    assert_eq!(music.find(vec![music.item("Dawn"), artist]), not_dusk);
    let covers = wait(music.fixture.app.artwork_candidates(music.item("Dawn"))).unwrap();
    assert!(covers.iter().any(|image| image.kind == ArtworkKind::Poster && image.url.contains(DAWN)), "{covers:?}");

    let items = vec![music.item("Dawn"), music.item("Dusk"), artist];
    let job = music.fixture.app.start_artwork(music.library, items, Some(vec![ArtworkKind::Poster]));
    assert_eq!(music.fixture.finish(job), not_dusk);
    let files = music.fixture.files("Music/Foxes");
    let images: Vec<_> = files.iter().filter(|name| name.contains(".jpg")).collect();
    assert_eq!(images, ["Dawn/folder.jpg", "folder.jpg"]);
    assert!(!music.row("Dawn").attention.contains(&AttentionFlag::MissingPoster));
}

fn square(side: u32, color: u8) -> Vec<u8> {
    let mut content = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(side, side, image::Rgb([color, 0, 0]))
        .write_to(&mut content, image::ImageFormat::Png)
        .unwrap();
    content.into_inner()
}

/// A track of the album "Dusk", which no service knows, or of "Dawn".
fn with_covers(music: &Music, album: &str, number: &str, covers: &[(u8, &[u8])]) {
    let tags = [("ARTIST", "Foxes"), ("ALBUM", album), ("TRACKNUMBER", number), ("TITLE", number)];
    let content =
        covers.iter().fold(audio::mp3(&tags, 40), |song, (kind, image)| audio::with_picture(song, *kind, image));
    music.fixture.write_bytes(&format!("Music/Foxes/{album}/{number}.mp3"), &content);
}

#[test]
fn a_cover_in_the_files_is_taken_without_asking_anybody() {
    let (front, back, other, small) = (square(600, 1), square(600, 2), square(600, 3), square(90, 4));
    let music = Music::new(dawn(), &[]);
    for number in ["1", "2"] {
        with_covers(&music, "Dusk", number, &[(4, &back), (3, &front)]);
    }
    with_covers(&music, "Mixed", "1", &[(3, &front)]);
    with_covers(&music, "Mixed", "2", &[(3, &other), (3, b"no image")]);
    with_covers(&music, "Small", "1", &[(0, &small)]);
    music.fixture.scan(music.library);
    let songs = || {
        let files = music.fixture.files("Music").into_iter().filter(|file| file.ends_with("mp3"));
        files.map(|file| std::fs::read(music.fixture.path("Music").join(file)).unwrap()).collect::<Vec<_>>()
    };
    let before = songs();

    // The user can choose from all of them, each once.
    let choice = |album: &str| wait(music.fixture.app.artwork_candidates(music.item(album))).unwrap();
    let found = choice("Dusk");
    assert_eq!(found.iter().map(|image| (image.votes, image.width)).collect::<Vec<_>>(), [(2, Some(600)); 2]);
    assert!(found.iter().all(mm_domain::artwork::ArtworkCandidate::is_embedded));
    let mixed = choice("Mixed");
    assert_eq!(mixed.len(), 2);
    assert!(music.fixture.app.preview_image(&found[0].url, mm_app::ThumbnailWidth::W1280).is_some());

    let asked = music.server.requests().len();
    let cover = |album: &str| std::fs::read(music.fixture.path(&format!("Music/Foxes/{album}/folder.png"))).ok();
    let get = |album: &str| {
        let items = vec![music.item(album)];
        music.fixture.finish(music.fixture.app.start_artwork(music.library, items, Some(vec![ArtworkKind::Poster])))
    };
    assert_eq!(get("Dusk"), []);
    assert_eq!(cover("Dusk"), Some(front));
    assert_eq!(music.server.requests().len(), asked);
    assert!(!music.row("Dusk").attention.contains(&AttentionFlag::MissingPoster));

    assert_eq!(get("Mixed"), [("Mixed".to_owned(), ErrorCode::NoMatch)], "the user has to choose");
    assert_eq!(cover("Mixed"), None);
    let image = mm_app::ImageChoice::Url(mixed[1].url.clone());
    wait(music.fixture.app.set_artwork(music.item("Mixed"), ArtworkKind::Poster, image, Files::Write)).unwrap();
    assert_eq!(cover("Mixed"), Some(other));

    assert_eq!(get("Small"), []);
    assert_eq!(cover("Small"), Some(small), "better than none");
    assert_eq!(songs(), before, "no song changes");
}

/// The ids of the tags are those of another album.
#[test]
fn no_cover_comes_for_an_id_that_only_the_tags_know_and_that_looks_wrong() {
    let music = Music::new(dawn(), &[]);
    music.write("Howl", 1, &[("MUSICBRAINZ_RELEASEGROUPID", DAWN)]);
    music.fixture.scan(music.library);
    let job = music.fixture.app.start_artwork(music.library, vec![music.item("Howl")], None);
    assert_eq!(music.fixture.finish(job), [("Howl".to_owned(), ErrorCode::NoMatch)]);
    assert!(wait(music.fixture.app.artwork_candidates(music.item("Howl"))).is_ok(), "the user can look at them");
}

#[test]
fn discogs_is_asked_only_with_a_token_and_believed_only_for_the_same_album() {
    for (title, styles) in [("Dawn (Remastered)", vec!["Folk Rock".to_owned()]), ("Dusk", Vec::new())] {
        let mut replies = dawn();
        let master = json!({"id": 11, "title": title, "year": 2001, "styles": ["Folk Rock"]});
        replies.push(Reply::ok("/masters/11", &master.to_string()));
        let music = Music::new(replies, &[("Dawn", 3)]);
        let more = TestServer::start(audio_db());
        music.fixture.world.set_audio_db(&more.url);
        let is_asked = || music.server.requests().iter().any(|request| request.starts_with("/masters/"));
        assert_eq!(music.find(vec![music.item("Dawn")]), []);
        assert!(!is_asked());

        music.fixture.add_key("discogs");
        assert_eq!(music.find(vec![music.item("Dawn")]), []);
        assert!(is_asked());
        assert_eq!((music.album("Dawn").metadata.styles, music.album("Dawn").metadata.year), (styles, Some(1999)));
    }
}

fn reasons(result: &SearchResult) -> &[MatchReason] {
    &result.reasons
}

#[test]
fn an_id_of_the_tags_is_no_proof_for_another_album() {
    let of_dawn = [("MUSICBRAINZ_RELEASEGROUPID", DAWN)];
    for (artist, reason) in [("Wolves", MatchReason::ArtistDiffers), ("Foxes", MatchReason::TracksDiffer)] {
        let music = Music::new(dawn(), &[]);
        music.write_by(artist, "Something Else", 7, &of_dawn);
        music.fixture.scan(music.library);
        let before = music.album("Something Else");
        let item = music.item("Something Else");
        assert_eq!(music.find(vec![item]), [("Something Else".to_owned(), ErrorCode::NoMatch)]);
        assert_eq!(music.album("Something Else"), before);
        assert!(music.row("Something Else").attention.contains(&AttentionFlag::NeedsReview));
        let first = |music: &Music| {
            let first = wait(music.fixture.app.suggestions(item)).unwrap().remove(0);
            assert_eq!(first.id, id(Provider::MusicBrainzReleaseGroup, DAWN));
            assert!(reasons(&first).contains(&reason), "{artist}: {:?}", first.reasons);
        };
        first(&music);
        let Music { fixture, library, server } = music;
        first(&Music { fixture: fixture.reopen(), library, server });
    }
}

#[test]
fn a_changed_title_or_missing_tracks_do_not_speak_against_an_id() {
    for (title, tracks) in
        [("Dawn (Deluxe Edition)", 5), ("Dawn", 2), ("Morning Songs", 3), ("DAWN - Remastered 2009", 1)]
    {
        let music = Music::new(dawn(), &[]);
        music.write(title, tracks, &[("MUSICBRAINZ_RELEASEGROUPID", DAWN)]);
        music.fixture.scan(music.library);
        let album = ItemRef::Album(wait(music.fixture.app.albums(Some(music.library))).unwrap()[0].id);
        assert_eq!(music.find(vec![album]), [], "{title}, {tracks} tracks");
    }
}

#[test]
fn an_id_in_the_nfo_is_no_proof_for_another_artist() {
    for (name, is_same) in [("Wolves", false), ("The Foxes", true), ("Les Renards", true), ("Foxes feat. Wolves", true)]
    {
        let mut replies = dawn();
        let mut renamed: Value = serde_json::from_str(&artist()).unwrap();
        renamed["aliases"] = json!([{"name": "Les Renards"}]);
        replies[3] = Reply::ok(&format!("/artist/{FOXES}"), &renamed.to_string());
        let music = Music::new(replies, &[]);
        music.write_by(name, "Howl", 3, &[]);
        let nfo = format!("<artist><title>{name}</title><musicbrainzartistid>{FOXES}</musicbrainzartistid></artist>");
        music.fixture.write(&format!("Music/{name}/artist.nfo"), &nfo);
        music.fixture.scan(music.library);
        let before = music.artist();
        let item = ItemRef::Artist(before.id);
        let expected = if is_same { Vec::new() } else { vec![(name.to_owned(), ErrorCode::NoMatch)] };
        assert_eq!(music.find(vec![item]), expected, "{name}");
        if !is_same {
            assert_eq!(music.artist(), before);
            let first = wait(music.fixture.app.suggestions(item)).unwrap().remove(0);
            assert_eq!((first.id.value.as_str(), reasons(&first)), (FOXES, &[MatchReason::TitleDiffers][..]));
        }
    }
}

#[test]
fn a_single_is_not_taken_for_what_is_left_of_the_album() {
    let mut replies = dawn();
    replies[0] = Reply::ok("/release-group?", &found(&[group(DAWN, "Dawn"), group(DUSK, "Dawn")]));
    let all = release(&[200, 210, 220, 230, 240, 250, 260]);
    replies.insert(1, Reply::ok(&format!("/release?fmt=json&release-group={DAWN}"), &all));
    replies[2] = Reply::ok("/release?", &release(&[201]));
    let music = Music::new(replies, &[("Dawn", 1)]);
    assert_eq!(music.find(vec![music.item("Dawn")]), [("Dawn".to_owned(), ErrorCode::NoMatch)]);
}

const MERGED: &str = "30000000-0000-0000-0000-000000000002";

#[test]
fn another_edition_or_artist_id_of_the_same_album_deletes_nothing() {
    let edition: Value = {
        let page: Value = serde_json::from_str(&release(&[200, 210, 220])).unwrap();
        let mut edition = page["releases"][0].clone();
        edition["release-group"] = group(DAWN, "Dawn");
        edition
    };
    let of = |provider: &str, value: &str| format!("<{provider}>{value}</{provider}>");
    let same_group = of("musicbrainzreleasegroupid", DAWN);
    for ids in [
        of("musicbrainzalbumid", MERGED) + &same_group,
        of("musicbrainzalbumartistid", DUSK) + &same_group,
        of("audiodbalbumid", "5") + &same_group,
        // Merged into the other one: the service answers with the new id.
        of("musicbrainzreleasegroupid", DUSK),
        of("musicbrainzalbumid", "gone"),
    ] {
        let mut replies = dawn();
        replies.push(Reply::ok(&format!("/release/{MERGED}"), &edition.to_string()));
        replies.push(Reply::ok(&format!("/release-group/{DUSK}"), &group(DAWN, "Dawn").to_string()));
        let music = Music::new(replies, &[("Dawn", 3)]);
        let more = TestServer::start(audio_db_without_texts());
        music.fixture.world.set_audio_db(&more.url);
        let nfo = format!(
            "<album><title>Dawn</title><sorttitle>Aaa</sorttitle><review>Mine.</review><genre>Own</genre>{ids}</album>"
        );
        music.fixture.write("Music/Foxes/Dawn/album.nfo", &nfo);
        music.fixture.scan(music.library);
        assert_eq!(music.find(vec![music.item("Dawn")]), [], "{ids}");
        let album = music.album("Dawn").metadata;
        assert_eq!((album.review.as_deref(), album.sort_title.as_deref()), (Some("Mine."), Some("Aaa")), "{ids}");
        assert_eq!(album.genres, ["Own"], "{ids}");
        assert!(album.ids.contains(&id(Provider::MusicBrainzReleaseGroup, DAWN)), "{ids}: {:?}", album.ids);
    }
}

fn audio_db_without_texts() -> Vec<Reply> {
    let album = json!([{"idAlbum": "77", "strAlbum": "Dawn", "strMusicBrainzID": DAWN}]);
    let artist = json!([{"idArtist": "7", "strArtist": "Foxes", "strMusicBrainzID": FOXES}]);
    vec![
        Reply::ok("/123/album-mb.php", &json!({"album": album}).to_string()),
        Reply::ok("/123/artist-mb.php", &json!({"artists": artist}).to_string()),
        Reply::ok("/123/artist.php", &json!({"artists": artist}).to_string()),
    ]
}

#[test]
fn another_id_of_the_same_artist_deletes_nothing() {
    let music = Music::new(dawn(), &[("Dawn", 3)]);
    let more = TestServer::start(audio_db_without_texts());
    music.fixture.world.set_audio_db(&more.url);
    let nfo = format!(
        "<artist><title>Foxes</title><biography>Mine.</biography><genre>Own</genre>\
         <musicbrainzartistid>{FOXES}</musicbrainzartistid><audiodbartistid>5</audiodbartistid></artist>"
    );
    music.fixture.write("Music/Foxes/artist.nfo", &nfo);
    music.fixture.scan(music.library);
    assert_eq!(music.find(vec![ItemRef::Artist(music.artist().id)]), []);
    let artist = music.artist().metadata;
    assert_eq!((artist.biography.as_deref(), &artist.genres[..]), (Some("Mine."), &["Own".to_owned()][..]));
    assert!(artist.ids.contains(&id(Provider::AudioDbArtist, "7")));
}

#[test]
fn an_overloaded_service_pauses_the_job_and_does_not_end_it() {
    let mut replies = vec![Reply::status("/release-group?", 503).header("Retry-After: 0"); 60];
    replies.extend(dawn());
    let titles = ["Dawn", "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"];
    let music = Music::new(replies, &titles.map(|title| (title, 3)));
    let job = music.start(titles.iter().map(|title| music.item(title)).collect());
    assert_eq!(music.fixture.end_of(job), JobState::Done);
    let network = music.fixture.app.job_errors(job).into_iter().filter(|error| error.code != ErrorCode::NoMatch);
    assert_eq!((network.count(), music.waiting()), (0, 0));
    assert!(music.album("Dawn").metadata.ids.contains(&id(Provider::MusicBrainzReleaseGroup, DAWN)));
}

#[test]
fn a_server_that_is_broken_ends_the_job() {
    let titles = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];
    let music = Music::new(vec![Reply::status("/release-group?", 500)], &titles.map(|title| (title, 3)));
    let job = music.start(titles.iter().map(|title| music.item(title)).collect());
    assert_eq!(music.fixture.end_of(job), JobState::Failed);
    assert_eq!(music.waiting(), 12);
}

#[test]
fn a_waiting_job_is_remembered_before_it_begins() {
    let slow = Reply::ok("/release-group?", &found(&[])).after(Duration::from_secs(5));
    let music = Music::new(vec![slow], &[("Dawn", 3), ("Dusk", 3)]);
    let first = music.start(vec![music.item("Dawn")]);
    let second = music.start(vec![music.item("Dusk")]);
    for _ in 0..2000 {
        if music.waiting() == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(music.waiting(), 2);
    music.fixture.app.cancel_job(second);
    assert_eq!(music.waiting(), 1);
    music.fixture.app.cancel_job(first);
    music.fixture.end_of(first);
}

#[test]
fn what_a_second_source_did_not_answer_is_named_and_tried_again() {
    let music = Music::new(dawn(), &[("Dawn", 3)]);
    let broken = TestServer::start(vec![Reply::status("/123/", 429).header("Retry-After: 3600")]);
    music.fixture.world.set_audio_db(&broken.url);
    let job = music.start(vec![music.item("Dawn")]);
    let problems = music.fixture.finish(job);
    assert!(problems.contains(&("Dawn (TheAudioDB)".to_owned(), ErrorCode::RateLimited)), "{problems:?}");
    assert!(music.album("Dawn").metadata.ids.contains(&id(Provider::MusicBrainzReleaseGroup, DAWN)));
    let works = TestServer::start(audio_db());
    music.fixture.world.set_audio_db(&works.url);
    let again = music.fixture.app.retry_job(job, Files::AppOnly).unwrap();
    assert_eq!(music.fixture.finish(again), []);
    assert_eq!(music.album("Dawn").metadata.review.as_deref(), Some("Songs of the morning."));
}

#[test]
fn an_album_found_by_a_search_has_its_link_to_discogs() {
    let mut replies = dawn();
    let mut linked = group(DAWN, "Dawn");
    linked["relations"] = json!([{"type": "discogs", "url": {"resource": "https://www.discogs.com/master/11"}}]);
    replies[2] = Reply::ok(&format!("/release-group/{DAWN}"), &linked.to_string());
    replies.push(Reply::ok("/masters/11", &json!({"id": 11, "title": "Dawn", "styles": ["Folk Rock"]}).to_string()));
    let music = Music::new(replies, &[("Dawn", 3)]);
    music.fixture.add_key("discogs");
    assert_eq!(music.find(vec![music.item("Dawn")]), []);
    assert_eq!(music.album("Dawn").metadata.styles, ["Folk Rock"]);
}

#[test]
fn a_link_to_discogs_brings_the_edition_and_what_musicbrainz_has() {
    let of = |kind: &str| {
        format!("/url?fmt=json&inc=release-rels+release-group-rels&resource=https%3A%2F%2Fwww.discogs.com%2F{kind}")
    };
    let group_link = json!({"relations": [{"type": "discogs", "release_group": {"id": DAWN}}]}).to_string();
    let edition = json!({"id": 501, "title": "Dawn", "year": 1999, "master_id": 11, "styles": ["Folk Rock"],
        "formats": [{"name": "CD", "qty": "1", "descriptions": ["Limited Edition"]}, {"name": "DVD", "qty": "1"}]});
    let mut replies = dawn();
    replies.push(Reply::ok(&of("master%2F11"), &group_link));
    replies.push(Reply::ok("/releases/501", &edition.to_string()));
    // Five tracks on disk, three at the service: such an album is never taken by itself.
    let music = Music::new(replies, &[("Dawn", 5)]);
    music.fixture.add_key("discogs");
    let title = "https://www.discogs.com/de/release/501-Foxes-Dawn".to_owned();
    let query = SearchQuery { title, artist: Some("Foxes".to_owned()), ..SearchQuery::default() };
    let linked = wait(music.fixture.app.search(music.item("Dawn"), query)).unwrap();
    assert_eq!((linked.len(), linked[0].title.as_str()), (1, "Dawn"));
    assert_eq!(linked[0].music.as_ref().unwrap().note.as_deref(), Some("CD, Limited Edition + DVD"));
    assert!(linked[0].poster_url.as_ref().unwrap().contains(DAWN), "the cover of the same album");

    let title = linked[0].music.as_ref().unwrap().edition_title.clone();
    assert_eq!(title.as_deref(), Some("Dawn (Limited Edition)"));

    music.pick(music.item("Dawn"), Provider::DiscogsRelease, "501").unwrap();
    let album = music.album("Dawn").metadata;
    assert_eq!(album.styles, ["Folk Rock"]);
    for id in [id(Provider::DiscogsRelease, "501"), id(Provider::MusicBrainzReleaseGroup, DAWN)] {
        assert!(album.ids.contains(&id), "{:?}", album.ids);
    }

    // The title that the user agreed to stays, also with fresh tags and data.
    let options = ScrapeOptions { title, ..ScrapeOptions::default() };
    let item = music.item("Dawn");
    wait(music.fixture.app.apply_match(item, id(Provider::DiscogsRelease, "501"), options, Files::AppOnly)).unwrap();
    assert_eq!(music.item("Dawn (Limited Edition)"), item);
    let tags = [("ARTIST", "Foxes"), ("ALBUM", "Dawn"), ("TRACKNUMBER", "1"), ("TITLE", "Another")];
    music.fixture.write_bytes("Music/Foxes/Dawn/1.flac", &audio::flac(&tags, 200));
    music.fixture.scan(music.library);
    assert_eq!(music.item("Dawn (Limited Edition)"), item);
    assert_eq!(music.find(vec![item]), []);
    assert_eq!(music.item("Dawn (Limited Edition)"), item);
}

#[test]
fn without_any_source_nothing_is_resumed() {
    let music = Music::new(dawn(), &[("Dawn", 3)]);
    music.fixture.change_settings(|scrape| scrape.music_providers.clear());
    music.fixture.store().add_waiting_matches(&[music.item("Dawn")], "{}").unwrap();
    wait(music.fixture.app.resume_matches()).unwrap();
    assert!(music.fixture.app.jobs().iter().all(|job| job.progress.kind != JobKind::MatchMusic));
    assert_eq!(music.waiting(), 1);
}

#[test]
fn a_service_that_stays_overloaded_leaves_everything_waiting_and_the_job_can_be_cancelled() {
    let titles = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];
    for answer in [503, 429] {
        let music = Music::new(vec![Reply::status("/release-group?", answer)], &titles.map(|title| (title, 3)));
        let items = || titles.iter().map(|title| music.item(title)).collect();
        let job = music.start(items());
        assert_eq!(music.fixture.end_of(job), JobState::Done);
        assert_eq!((music.fixture.app.job_errors(job).len(), music.waiting()), (12, 12));

        music.fixture.world.set_busy_pause(Duration::from_hours(1));
        let job = music.start(items());
        let status = || music.fixture.app.jobs().into_iter().find(|status| status.progress.id == job).unwrap().progress;
        while !status().is_paused {
            std::thread::sleep(Duration::from_millis(1));
        }
        music.fixture.app.cancel_job(job);
        assert_eq!((music.fixture.end_of(job), status().is_paused, music.waiting()), (JobState::Cancelled, false, 0));
    }
}

#[test]
fn a_locked_id_is_believed_whatever_the_tags_say() {
    let music = Music::new(dawn(), &[]);
    music.write_by("Wolves", "Something Else", 7, &[("MUSICBRAINZ_RELEASEGROUPID", DAWN)]);
    music.fixture.scan(music.library);
    music.change("Something Else", |album| _ = album.locked.fields.insert(LockableField::ExternalIds));
    assert_eq!(music.find(vec![music.item("Something Else")]), []);
    assert_eq!(music.album("Dawn").metadata.year, Some(1999));
}

#[test]
fn another_album_the_user_picks_brings_its_own_data() {
    let music = Music::new([dusk(), dawn()].concat(), &[("Dawn", 3)]);
    music.fixture.write(
        "Music/Foxes/Dawn/album.nfo",
        &format!(
            "<album><title>Dawn</title><review>Of Dawn.</review>\
             <musicbrainzreleasegroupid>{DAWN}</musicbrainzreleasegroupid></album>"
        ),
    );
    music.fixture.scan(music.library);
    let item = music.item("Dawn");
    music.pick(item, Provider::MusicBrainzReleaseGroup, DAWN).unwrap();
    assert_eq!(music.album("Dawn").metadata.review.as_deref(), Some("Of Dawn."));
    music.pick(item, Provider::MusicBrainzReleaseGroup, DUSK).unwrap();
    assert_eq!(music.album("Dusk").metadata.review, None);
}
