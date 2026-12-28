//! Builders for invented items.

#![allow(dead_code, reason = "every test file uses its own part")]

use std::path::PathBuf;

use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{EpisodeId, LibraryId, MediaFileId, MovieId, RootId, ShowId, Timestamp};
use mm_domain::library::{Library, LibraryKind, LibraryRoot};
use mm_domain::locks::LockedFields;
use mm_domain::metadata::{ExternalId, Person, PersonRole, Provider, Rating, UserState};
use mm_domain::movies::{Movie, MovieLayout, MovieMetadata};
use mm_domain::streams::{AudioStream, HdrFormat, MediaInfo, VideoStream};
use mm_domain::tv::{Episode, EpisodeMetadata, EpisodeNumber, EpisodeNumbers, EpisodeOrder, Show, ShowMetadata};
use mm_store::Store;
use tempfile::TempDir;

pub struct Fixture {
    pub store: Store,
    pub folder: TempDir,
}

pub fn fixture() -> Fixture {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(&folder.path().join("library.db")).unwrap();
    Fixture { store, folder }
}

pub fn library(name: &str, kind: LibraryKind, paths: &[&str]) -> Library {
    Library {
        id: LibraryId::NEW,
        name: name.to_owned(),
        kind,
        color: "teal".to_owned(),
        icon: "film".to_owned(),
        roots: paths.iter().map(|path| LibraryRoot { id: RootId::NEW, path: PathBuf::from(path) }).collect(),
        metadata_language: "de".to_owned(),
        set_info_folder: None,
        profile: None,
        rename_profile: None,
    }
}

/// Saves a library with one root and returns it with its ids.
pub fn saved_library(store: &Store, name: &str, kind: LibraryKind) -> Library {
    let id = store.save_library(&library(name, kind, &[&format!("/media/{name}")])).unwrap();
    store.libraries().unwrap().into_iter().find(|library| library.id == id).unwrap()
}

pub fn movie(library: &Library, title: &str, files: Vec<MediaFile>) -> Movie {
    Movie {
        id: MovieId::NEW,
        library_id: library.id,
        root_id: library.roots[0].id,
        folder: PathBuf::from(title),
        layout: MovieLayout::OwnFolder,
        metadata: MovieMetadata { title: title.to_owned(), ..Default::default() },
        locked: LockedFields::default(),
        user: UserState::default(),
        edition: None,
        source: None,
        set_id: None,
        added: Timestamp(1_700_000_000),
        original_filename: None,
        files,
    }
}

pub fn show(library: &Library, title: &str, files: Vec<MediaFile>) -> Show {
    Show {
        id: ShowId::NEW,
        library_id: library.id,
        root_id: library.roots[0].id,
        folder: PathBuf::from(title),
        metadata: ShowMetadata { title: title.to_owned(), ..Default::default() },
        locked: LockedFields::default(),
        order: EpisodeOrder::Aired,
        alternative: None,
        user_rating: None,
        note: None,
        added: Timestamp(1_700_000_000),
        files,
    }
}

pub fn episode(show: ShowId, season: u32, number: u32, files: Vec<MediaFile>) -> Episode {
    Episode {
        id: EpisodeId::NEW,
        show_id: show,
        numbers: EpisodeNumbers { aired: Some(EpisodeNumber { season, episode: number }), ..Default::default() },
        metadata: EpisodeMetadata { title: format!("Episode {number}"), ..Default::default() },
        locked: LockedFields::default(),
        user: UserState::default(),
        source: None,
        added: Timestamp(1_700_000_000),
        original_filename: None,
        files,
    }
}

pub fn file(library: &Library, path: &str, role: FileRole) -> MediaFile {
    MediaFile {
        id: MediaFileId::NEW,
        root_id: library.roots[0].id,
        path: PathBuf::from(path),
        role,
        size: 1000,
        modified: Timestamp(1_700_000_000),
        part: None,
        version: None,
        missing: false,
        info: None,
    }
}

pub fn artwork(library: &Library, path: &str, kind: ArtworkKind) -> MediaFile {
    file(library, path, FileRole::Artwork(kind))
}

pub fn info(width: u32, height: u32, hdr: &[HdrFormat], languages: &[&str]) -> MediaInfo {
    MediaInfo {
        container: "matroska".to_owned(),
        duration_secs: Some(7200),
        video: Some(VideoStream {
            codec: "hevc".to_owned(),
            width,
            height,
            aspect_ratio: Some(1.78),
            frame_rate: Some(23.976),
            bit_depth: Some(10),
            bitrate: Some(20_000_000),
            hdr: hdr.to_vec(),
        }),
        audio: languages.iter().map(|language| audio(language)).collect(),
        subtitles: Vec::new(),
    }
}

fn audio(language: &str) -> AudioStream {
    AudioStream {
        codec: "eac3".to_owned(),
        profile: None,
        channels: 6,
        bitrate: None,
        language: Some(language.to_owned()),
        title: None,
        default: false,
    }
}

pub fn person(name: &str, role: PersonRole) -> Person {
    Person {
        name: name.to_owned(),
        role,
        character: Some("Someone".to_owned()),
        image_url: Some("https://images.example/person.jpg".to_owned()),
        ids: vec![id(Provider::Tmdb, "77")],
    }
}

pub fn id(provider: Provider, value: &str) -> ExternalId {
    ExternalId { provider, value: value.to_owned() }
}

pub fn rating(value: f32, max: f32) -> Rating {
    Rating { provider: Provider::Tmdb, value, max, votes: 1200 }
}
