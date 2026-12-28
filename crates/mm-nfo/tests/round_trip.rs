//! What is written is read back, for every server.

#![allow(clippy::unwrap_used, clippy::unnecessary_wraps, reason = "helpers of tests")]

mod common;

use common::{all_servers, options, utc};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::Timestamp;
use mm_domain::metadata::{Certification, ExternalId, Person, PersonRole, Provider, Rating, Trailer, UserState};
use mm_domain::movies::{MovieMetadata, SetReference};
use mm_domain::profile::MediaServer::{self, Emby, Jellyfin, Kodi, Plex};
use mm_domain::release::{Edition, MediaSource};
use mm_domain::streams::{AudioStream, HdrFormat, MediaInfo, SubtitleStream, VideoStream};
use mm_domain::tv::{EpisodeMetadata, EpisodeNumber, SeasonMetadata, ShowMetadata, ShowStatus};
use mm_nfo::movies::{self, MovieNfo};
use mm_nfo::sets::{self, MovieSetNfo};
use mm_nfo::tv::episodes::{self, EpisodeNfo};
use mm_nfo::tv::seasons::{self, SeasonNfo};
use mm_nfo::tv::shows::{self, SeasonText, ShowNfo};
use mm_nfo::{ArtworkUrl, WriteOptions};
use time::macros::date;

fn text(text: &str) -> Option<String> {
    Some(text.to_owned())
}

fn id(provider: Provider, value: &str) -> ExternalId {
    ExternalId { provider, value: value.to_owned() }
}

fn person(name: &str, role: PersonRole, character: Option<&str>) -> Person {
    Person {
        name: name.to_owned(),
        role,
        character: character.map(str::to_owned),
        image_url: text("https://example.org/p.jpg?a=1&b=2"),
        ids: vec![id(Provider::Tmdb, "3"), id(Provider::Imdb, "nm0000148")],
    }
}

fn image(kind: ArtworkKind, season: Option<i32>) -> ArtworkUrl {
    ArtworkUrl { kind, season, url: format!("https://example.org/{kind:?}{season:?}.jpg") }
}

fn ratings() -> Vec<Rating> {
    vec![
        Rating { provider: Provider::Tmdb, value: 7.9, max: 10.0, votes: 13_800 },
        Rating { provider: Provider::Metacritic, value: 84.0, max: 100.0, votes: 15 },
    ]
}

fn crew() -> Vec<Person> {
    vec![
        person("Hampton Fancher", PersonRole::Writer, None),
        person("Ridley Scott", PersonRole::Director, None),
        person("Michael Deeley", PersonRole::Producer, None),
        person("Bud Yorkin", PersonRole::Producer, Some("Executive Producer")),
        person("Vangelis", PersonRole::Composer, None),
        person("Syd Mead", PersonRole::Other, Some("Visual Futurist")),
    ]
}

fn certification() -> Option<Certification> {
    Some(Certification { country: text("DE"), value: "FSK 16".to_owned() })
}

fn user() -> UserState {
    UserState {
        watched: true,
        play_count: 2,
        last_played: Some(Timestamp(1_767_647_400)),
        rating: Some(8.5),
        note: text("Bought <2025> & loved\nit"),
    }
}

fn media_info() -> MediaInfo {
    let audio = |codec: &str, profile: Option<&str>, channels, language: &str| AudioStream {
        codec: codec.to_owned(),
        profile: profile.map(str::to_owned),
        channels,
        bitrate: None,
        language: text(language),
        title: None,
        default: false,
    };
    MediaInfo {
        container: String::new(),
        duration_secs: Some(7024),
        video: Some(VideoStream {
            codec: "hevc".to_owned(),
            width: 3840,
            height: 1600,
            aspect_ratio: Some(2.4),
            frame_rate: None,
            bit_depth: None,
            bitrate: None,
            hdr: vec![HdrFormat::DolbyVision],
        }),
        audio: vec![audio("truehd", Some("Dolby Atmos"), 8, "en"), audio("ac3", None, 6, "de")],
        subtitles: vec![SubtitleStream {
            codec: String::new(),
            language: text("de"),
            title: None,
            default: false,
            forced: false,
        }],
    }
}

fn movie() -> MovieNfo {
    MovieNfo {
        metadata: MovieMetadata {
            title: "Blade Runner".to_owned(),
            original_title: text("Blade Runner"),
            sort_title: text("Blade Runner 1"),
            tagline: text("Man has made his match."),
            plot: text("Line 1\n\nLine \"2\" <b>"),
            outline: text("Short"),
            year: Some(1982),
            release_date: Some(date!(1982 - 06 - 25)),
            runtime_minutes: Some(117),
            certification: certification(),
            genres: vec!["Science Fiction".to_owned(), "Drama".to_owned()],
            tags: vec!["cyberpunk / noir".to_owned()],
            studios: vec!["Warner Bros.".to_owned()],
            countries: vec!["US".to_owned()],
            spoken_languages: vec!["en".to_owned(), "de".to_owned()],
            ratings: ratings(),
            top250: Some(180),
            ids: vec![id(Provider::Tmdb, "78"), id(Provider::Imdb, "tt0083658"), id(Provider::Wikidata, "Q184843")],
            cast: vec![
                person("Harrison Ford", PersonRole::Actor, Some("Deckard")),
                person("Guest", PersonRole::GuestStar, None),
            ],
            crew: crew(),
            trailers: vec![
                Trailer { name: "Final Cut".to_owned(), url: "https://www.youtube.com/watch?v=eogpIG53Cis".to_owned() },
                Trailer { name: String::new(), url: "https://example.org/t.mp4?a=1&b=2".to_owned() },
            ],
            set: Some(SetReference {
                name: "Blade Runner Collection".to_owned(),
                plot: text("Replicants."),
                ids: vec![id(Provider::Tmdb, "422837")],
            }),
        },
        user: user(),
        locked: true,
        added: Some(Timestamp(1_767_348_000)),
        edition: Some(Edition::FinalCut),
        source: Some(MediaSource::UhdBluray),
        original_filename: text("Blade.Runner.1982.mkv"),
        artwork: vec![
            image(ArtworkKind::Poster, None),
            image(ArtworkKind::Disc, None),
            image(ArtworkKind::Fanart, None),
        ],
        media_info: Some(media_info()),
    }
}

fn read_back(nfo: &MovieNfo, options: &WriteOptions) -> MovieNfo {
    let written = movies::write(nfo, None, options).unwrap();
    let read = movies::read(written.as_bytes(), utc).unwrap();
    assert!(!read.damaged, "{written}");
    assert_eq!(movies::write(&read.nfo, Some(written.as_bytes()), options).unwrap(), written, "stable");
    read.nfo
}

#[test]
fn a_movie_survives_for_every_server() {
    let servers: [&[MediaServer]; 5] =
        [&[Plex, Emby, Jellyfin, Kodi], &[Plex, Emby, Jellyfin], &[Emby], &[Jellyfin], &[Kodi]];
    for servers in servers {
        let mut expected = movie();
        let serves_media_browser = servers.contains(&Emby) || servers.contains(&Jellyfin);
        expected.locked = serves_media_browser;
        if !serves_media_browser {
            expected.metadata.set.as_mut().unwrap().ids.clear();
        }
        if !servers.contains(&Kodi) {
            expected.metadata.top250 = None;
        }
        assert_eq!(read_back(&movie(), &options(servers)), expected, "{servers:?}");
    }
}

#[test]
fn plex_alone_gets_no_cast() {
    let read = read_back(&movie(), &options(&[Plex]));
    assert_eq!(read.metadata.cast, Vec::new());
    assert_eq!(read.metadata.crew, movie().metadata.crew);
}

#[test]
fn an_empty_movie_has_no_empty_elements() {
    let nfo = MovieNfo::default();
    let written = movies::write(&nfo, None, &all_servers()).unwrap();
    let body = written.split_once("-->\n").unwrap().1;
    assert_eq!(body, "<movie>\n  <watched>false</watched>\n  <playcount>0</playcount>\n</movie>\n");
    assert_eq!(read_back(&nfo, &all_servers()), nfo);
}

/// The names and places the servers rely on.
#[test]
fn a_movie_is_written_as_the_servers_expect_it() {
    let written = movies::write(&movie(), None, &all_servers()).unwrap();
    assert!(
        written.starts_with(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<!-- created by MediaManager "
        )
    );
    for expected in [
        "\n    <rating name=\"themoviedb\" max=\"10\" default=\"true\">\n      <value>7.9</value>\n      <votes>13800</votes>",
        "\n    <rating name=\"metacritic\" max=\"100\" default=\"false\">",
        "\n  <rating>7.9</rating>\n  <votes>13800</votes>\n  <userrating>8.5</userrating>\n  <top250>180</top250>",
        "\n  <set tmdbcolid=\"422837\">\n    <name>Blade Runner Collection</name>",
        "\n  <collectionnumber>422837</collectionnumber>",
        "\n  <thumb aspect=\"discart\">",
        "\n  <mpaa>DE:FSK 16</mpaa>\n  <certification>DE:FSK 16</certification>\n  <id>tt0083658</id>\n  <tmdbid>78</tmdbid>",
        "\n  <uniqueid type=\"tmdb\" default=\"false\">78</uniqueid>\n  <uniqueid type=\"imdb\" default=\"true\">",
        "\n  <premiered>1982-06-25</premiered>",
        ">plugin://plugin.video.youtube/play/?video_id=eogpIG53Cis</trailer>",
        "\n  <lastplayed>2026-01-05 21:10:00</lastplayed>\n  <dateadded>2026-01-02 10:00:00</dateadded>\n  <lockdata>true<",
        "<hdrtype>dolbyvision</hdrtype>",
        "<codec>truehd_atmos</codec>\n        <language>eng</language>\n        <channels>8</channels>",
        "<resolution>4K</resolution>",
        "\n  <source>UHD_BLURAY</source>\n  <edition>Final Cut</edition>",
        "\n  <videoassettitle>Final Cut</videoassettitle>",
    ] {
        assert!(written.contains(expected), "{expected}\nis missing in\n{written}");
    }
    let place = |tag: &str| written.rfind(tag).unwrap();
    assert!(place("<credits") > place("</actor>"), "Emby reads the crew after the actors only");
}

#[test]
fn a_show_survives() {
    let nfo = ShowNfo {
        metadata: ShowMetadata {
            title: "Dark".to_owned(),
            plot: text("A family saga."),
            year: Some(2017),
            first_aired: Some(date!(2017 - 12 - 01)),
            ended: Some(date!(2020 - 06 - 27)),
            status: Some(ShowStatus::Ended),
            certification: certification(),
            ratings: ratings(),
            ids: vec![id(Provider::Tmdb, "70523"), id(Provider::Imdb, "tt5753856"), id(Provider::Tvmaze, "17861")],
            cast: vec![person("Louis Hofmann", PersonRole::Actor, Some("Jonas"))],
            crew: vec![person("Baran bo Odar", PersonRole::Creator, None)],
            ..Default::default()
        },
        seasons: [
            (0, SeasonText { title: text("Extras"), plot: None }),
            (1, SeasonText { title: text("One"), plot: text("P") }),
        ]
        .into(),
        watched: true,
        user_rating: Some(9.0),
        note: text("note"),
        locked: true,
        added: Some(Timestamp(1_767_348_000)),
        artwork: vec![
            image(ArtworkKind::Poster, None),
            image(ArtworkKind::Poster, Some(1)),
            image(ArtworkKind::Fanart, None),
        ],
    };
    let written = shows::write(&nfo, None, &all_servers()).unwrap();
    assert_eq!(shows::read(written.as_bytes(), utc).unwrap().nfo, nfo);
    for expected in [
        r#"<episodeguide>{"tmdb":"70523","imdb":"tt5753856","tvmaze":"17861"}</episodeguide>"#,
        r#"<thumb aspect="poster" type="season" season="1">"#,
        r#"<namedseason number="1">One</namedseason>"#,
        "<status>Ended</status>\n  <enddate>2020-06-27</enddate>",
    ] {
        assert!(written.contains(expected), "{expected}\nis missing in\n{written}");
    }
}

#[test]
fn a_season_and_a_set_survive() {
    let season = SeasonNfo {
        number: Some(0),
        show_title: text("Dark"),
        metadata: SeasonMetadata {
            title: "Extras".to_owned(),
            plot: text("Plot"),
            first_aired: Some(date!(2017 - 12 - 01)),
            ids: vec![id(Provider::Tvdb, "7"), id(Provider::Tmdb, "8")],
        },
        locked: true,
        artwork: vec![image(ArtworkKind::Poster, None)],
    };
    let written = seasons::write(&season, None, &all_servers()).unwrap();
    assert_eq!(seasons::read(written.as_bytes()).unwrap().nfo, season);

    let set = MovieSetNfo {
        title: "Blade Runner Collection".to_owned(),
        sort_title: text("Blade"),
        plot: text("Replicants"),
        ids: vec![id(Provider::Tmdb, "422837")],
        locked: true,
        artwork: vec![image(ArtworkKind::Fanart, None)],
    };
    let written = sets::write(&set, None, &all_servers()).unwrap();
    assert_eq!(sets::read(written.as_bytes()).unwrap().nfo, set);
}

#[test]
fn several_episodes_share_a_file() {
    let episode = |number| EpisodeNfo {
        former_number: None,
        number: Some(EpisodeNumber { season: 1, episode: number }),
        display_number: Some(EpisodeNumber { season: 0, episode: 4 }),
        show_title: text("Dark"),
        studios: vec!["Netflix".to_owned()],
        certification: certification(),
        metadata: EpisodeMetadata {
            title: format!("Part {number}"),
            first_aired: Some(date!(2017 - 12 - 01)),
            runtime_minutes: Some(52),
            ratings: ratings(),
            ids: vec![id(Provider::Tvdb, "9"), id(Provider::Tmdb, "1372999")],
            cast: vec![person("Guest", PersonRole::GuestStar, Some("X"))],
            crew: crew(),
            ..Default::default()
        },
        user: user(),
        locked: true,
        added: Some(Timestamp(1_767_348_000)),
        source: Some(MediaSource::WebDl),
        original_filename: text("dark.mkv"),
        artwork: vec![image(ArtworkKind::Thumb, None)],
        media_info: Some(media_info()),
    };
    let both = [episode(1), episode(2)];
    let written = episodes::write(&both, &[], None, &all_servers()).unwrap();
    assert_eq!(episodes::read(written.as_bytes(), utc).unwrap().nfo, both);
    assert_eq!(written.matches("<?xml").count(), 1);
    assert_eq!(written.matches("<episodenumberend>2</episodenumberend>").count(), 2);
    let one = episodes::write(&both[..1], &[], None, &all_servers()).unwrap();
    assert!(!one.contains("episodenumberend"));
}
