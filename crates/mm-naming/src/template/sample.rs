//! Invented items for the live example on the settings page.

use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{
    AlbumId, ArtistId, EpisodeId, LibraryId, MediaFileId, MovieId, RootId, SeasonId, ShowId, Timestamp, TrackId,
};
use mm_domain::locks::LockedFields;
use mm_domain::metadata::{Certification, ExternalId, Person, PersonRole, Provider, Rating, UserState};
use mm_domain::movies::{Movie, MovieLayout, MovieMetadata, SetReference};
use mm_domain::music::{Album, AlbumMetadata, Track, TrackTags};
use mm_domain::release::{Edition, MediaSource};
use mm_domain::streams::{AudioStream, HdrFormat, MediaInfo, SubtitleStream, VideoStream};
use mm_domain::tv::{
    Episode, EpisodeMetadata, EpisodeNumber, EpisodeNumbers, EpisodeOrder, Season, SeasonMetadata, Show, ShowMetadata,
    ShowStatus,
};
use time::{Date, Month};

use super::{
    AlbumValues, ArtistValues, EpisodeValues, MovieValues, SeasonValues, Template, TemplateError, TemplateKind,
    TrackValues,
};

/// What a template makes of an invented movie, episode or album. Empty for an empty template.
///
/// # Errors
/// The first mistake in the template.
pub fn example(kind: TemplateKind, template: &str) -> Result<String, TemplateError> {
    let template = Template::parse(kind, template)?;
    Ok(match kind {
        TemplateKind::MovieFolder | TemplateKind::MovieFile => {
            let movie = movie();
            template.render(&MovieValues {
                movie: &movie,
                set: Some(("The Harbour Collection", Some(2))),
                video: movie.files.first(),
                edition: movie.edition.as_ref(),
            })
        }
        TemplateKind::ShowFolder | TemplateKind::SeasonFolder | TemplateKind::EpisodeFile => {
            let (show, seasons, episode) = (show(), [season()], episode());
            let season = SeasonValues { show: &show, season: Some(1), seasons: &seasons };
            if kind == TemplateKind::EpisodeFile {
                template.render(&EpisodeValues { season, episodes: &[&episode], video: episode.files.first() })
            } else {
                template.render(&season)
            }
        }
        TemplateKind::ArtistFolder => template.render(&ArtistValues { name: ARTIST, parent: Path::new("Rock") }),
        TemplateKind::AlbumFolder => template.render(&AlbumValues { artist: ARTIST, album: &album() }),
        TemplateKind::TrackFile => {
            let album = album();
            template.render(&TrackValues {
                album: AlbumValues { artist: ARTIST, album: &album },
                track: &track(),
                disc: Some(2),
            })
        }
    })
}

const ARTIST: &str = "The Paper Foxes";

fn album() -> Album {
    Album {
        id: AlbumId::NEW,
        library_id: LibraryId::NEW,
        artist_id: ArtistId::NEW,
        root_id: RootId::NEW,
        folder: PathBuf::from("Rock/The Paper Foxes/low_tide"),
        metadata: AlbumMetadata {
            title: "Low Tide".to_owned(),
            year: Some(2019),
            genres: vec!["Rock".to_owned(), "Folk".to_owned()],
            ..AlbumMetadata::default()
        },
        locked: LockedFields::default(),
        tag_problems: Vec::new(),
        added: Timestamp(0),
        files: Vec::new(),
    }
}

fn track() -> Track {
    Track {
        id: TrackId::NEW,
        album_id: None,
        root_id: RootId::NEW,
        disc: Some(2),
        number: Some(4),
        title: "Snowed In".to_owned(),
        tags: TrackTags { artist: Some("The Paper Foxes feat. Mara Lind".to_owned()), ..TrackTags::default() },
        audio: None,
        files: Vec::new(),
    }
}

fn movie() -> Movie {
    let person =
        |name: &str, role| Person { name: name.to_owned(), role, character: None, image_url: None, ids: Vec::new() };
    Movie {
        id: MovieId::NEW,
        library_id: LibraryId::NEW,
        root_id: RootId::NEW,
        folder: PathBuf::from("Drama/The.Harbour.2.2019"),
        layout: MovieLayout::OwnFolder,
        metadata: MovieMetadata {
            title: "The Harbour: Low Tide".to_owned(),
            original_title: Some("Der Hafen: Ebbe".to_owned()),
            sort_title: Some("Harbour 2".to_owned()),
            year: Some(2019),
            release_date: Date::from_calendar_date(2019, Month::March, 14).ok(),
            certification: Some(Certification { country: Some("DE".to_owned()), value: "FSK 12".to_owned() }),
            genres: vec!["Drama".to_owned(), "Mystery".to_owned()],
            tags: vec!["sea".to_owned()],
            studios: vec!["Lighthouse Pictures".to_owned()],
            spoken_languages: vec!["de".to_owned()],
            ratings: vec![Rating { provider: Provider::Imdb, value: 7.8, max: 10.0, votes: 1200 }],
            ids: ids(),
            cast: vec![person("Mara Lind", PersonRole::Actor)],
            crew: vec![person("Jonas Weber", PersonRole::Director), person("Ida Brandt", PersonRole::Writer)],
            set: Some(SetReference { name: "The Harbour Collection".to_owned(), ..SetReference::default() }),
            ..MovieMetadata::default()
        },
        locked: LockedFields::default(),
        user: UserState { note: Some("Favourite".to_owned()), ..UserState::default() },
        edition: Some(Edition::DirectorsCut),
        source: Some(MediaSource::Bluray),
        set_id: None,
        added: Timestamp(0),
        original_filename: Some("The.Harbour.2.2019.1080p.mkv".to_owned()),
        files: vec![video("Drama/The.Harbour.2.2019/The.Harbour.2.2019.1080p.mkv")],
    }
}

fn show() -> Show {
    Show {
        id: ShowId::NEW,
        library_id: LibraryId::NEW,
        root_id: RootId::NEW,
        folder: PathBuf::from("Drama/Northern Lights"),
        metadata: ShowMetadata {
            title: "The Northern Lights".to_owned(),
            original_title: Some("Nordlicht".to_owned()),
            year: Some(2021),
            status: Some(ShowStatus::Ended),
            ids: ids(),
            ..ShowMetadata::default()
        },
        locked: LockedFields::default(),
        order: EpisodeOrder::Aired,
        alternative: None,
        user_rating: None,
        note: None,
        added: Timestamp(0),
        files: Vec::new(),
    }
}

fn season() -> Season {
    Season {
        id: SeasonId::NEW,
        show_id: ShowId::NEW,
        number: 1,
        metadata: SeasonMetadata { title: "First Winter".to_owned(), ..SeasonMetadata::default() },
        locked: LockedFields::default(),
        files: Vec::new(),
    }
}

fn episode() -> Episode {
    let number = EpisodeNumber { season: 1, episode: 4 };
    Episode {
        id: EpisodeId::NEW,
        show_id: ShowId::NEW,
        numbers: EpisodeNumbers {
            aired: Some(number),
            dvd: Some(number),
            absolute: Some(4),
            ..EpisodeNumbers::default()
        },
        metadata: EpisodeMetadata {
            title: "Snowed In".to_owned(),
            original_title: Some("Eingeschneit".to_owned()),
            first_aired: Date::from_calendar_date(2021, Month::November, 5).ok(),
            ..EpisodeMetadata::default()
        },
        locked: LockedFields::default(),
        user: UserState::default(),
        source: Some(MediaSource::WebDl),
        added: Timestamp(0),
        original_filename: Some("northern.lights.104.mkv".to_owned()),
        files: vec![video("Drama/Northern Lights/Season 01/northern.lights.104.mkv")],
    }
}

fn ids() -> Vec<ExternalId> {
    let id = |provider, value: &str| ExternalId { provider, value: value.to_owned() };
    vec![id(Provider::Imdb, "tt1234567"), id(Provider::Tmdb, "12345"), id(Provider::Tvdb, "67890")]
}

fn video(path: &str) -> MediaFile {
    let audio = |codec: &str, channels, language: &str, default| AudioStream {
        codec: codec.to_owned(),
        profile: None,
        channels,
        bitrate: None,
        language: Some(language.to_owned()),
        title: None,
        default,
    };
    MediaFile {
        id: MediaFileId::NEW,
        root_id: RootId::NEW,
        path: PathBuf::from(path),
        role: FileRole::Video,
        size: 8_400_000_000,
        modified: Timestamp(0),
        part: None,
        version: None,
        missing: false,
        info: Some(MediaInfo {
            container: "matroska".to_owned(),
            duration_secs: Some(6300),
            video: Some(VideoStream {
                codec: "hevc".to_owned(),
                width: 1920,
                height: 800,
                aspect_ratio: Some(2.4),
                frame_rate: Some(23.976),
                bit_depth: Some(10),
                bitrate: None,
                hdr: vec![HdrFormat::Hdr10],
            }),
            audio: vec![audio("eac3", 6, "de", true), audio("aac", 2, "en", false)],
            subtitles: vec![SubtitleStream {
                codec: "subrip".to_owned(),
                language: Some("de".to_owned()),
                title: None,
                default: false,
                forced: false,
            }],
        }),
    }
}
