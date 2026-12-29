#![allow(clippy::unwrap_used, reason = "the lint's test exemption misses helpers")]

mod common;

use std::path::{Path, PathBuf};

use common::{file, fixture, saved_library};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{AlbumId, ArtistId, ItemRef, Timestamp, TrackId};
use mm_domain::library::{Library, LibraryKind};
use mm_domain::locks::LockedFields;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::music::{
    Album, AlbumMetadata, Artist, ArtistMetadata, AudioFormat, TagProblem, Track, TrackTags, VARIOUS_ARTISTS,
};
use mm_domain::rows::AttentionFlag;

fn artist(library: &Library, name: &str, home: Option<&str>) -> Artist {
    Artist {
        id: ArtistId::NEW,
        library_id: library.id,
        home: home.map(|folder| (library.roots[0].id, folder.into())),
        metadata: ArtistMetadata { name: name.to_owned(), ..Default::default() },
        locked: LockedFields::default(),
        added: Timestamp(5),
        files: Vec::new(),
    }
}

fn album(library: &Library, artist: ArtistId, folder: &str, files: Vec<MediaFile>) -> Album {
    Album {
        id: AlbumId::NEW,
        library_id: library.id,
        artist_id: artist,
        root_id: library.roots[0].id,
        folder: folder.into(),
        metadata: AlbumMetadata { title: "Long Night".to_owned(), year: Some(2003), ..Default::default() },
        locked: LockedFields::default(),
        tag_problems: vec![TagProblem::DiscNotInTags],
        added: Timestamp(5),
        files,
    }
}

fn track(library: &Library, path: &str, disc: u32, number: u32, format: &str) -> Track {
    let audio = AudioFormat {
        name: format.to_owned(),
        lossless: format == "FLAC",
        duration_seconds: 60,
        bitrate: Some(900),
        sample_rate: Some(44_100),
        bit_depth: Some(16),
        channels: Some(2),
    };
    Track {
        id: TrackId::NEW,
        album_id: None,
        root_id: library.roots[0].id,
        disc: Some(disc),
        number: Some(number),
        title: path.to_owned(),
        tags: TrackTags { title: Some(path.to_owned()), ..Default::default() },
        audio: Some(audio),
        files: vec![file(library, path, FileRole::Audio)],
    }
}

#[test]
fn albums_come_back_as_they_were_saved_and_show_in_rows() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Songs", LibraryKind::Music);
    let foxes = store.save_artists(&[artist(&library, "Foxes", Some("Foxes"))]).unwrap()[0];
    let poster = FileRole::Artwork(ArtworkKind::Poster);
    let images =
        vec![file(&library, "Foxes/N/cover.jpg", poster.clone()), file(&library, "Foxes/N/folder.jpg", poster)];
    let tracks = vec![
        track(&library, "Foxes/N/2.flac", 2, 1, "FLAC"),
        track(&library, "Foxes/N/1.flac", 1, 7, "FLAC"),
        track(&library, "Foxes/N/3.mp3", 1, 2, "MP3"),
    ];
    let id = store.save_albums(&[(album(&library, foxes, "Foxes/N", images), tracks)]).unwrap()[0];

    let stored = store.album(id).unwrap().unwrap();
    assert_eq!((stored.artist_id, stored.folder.as_path(), stored.files.len()), (foxes, Path::new("Foxes/N"), 2));
    let tracks = store.tracks(id).unwrap();
    assert_eq!(
        tracks.iter().map(|track| (track.disc, track.number)).collect::<Vec<_>>(),
        [(Some(1), Some(2)), (Some(1), Some(7)), (Some(2), Some(1))]
    );
    assert_eq!(tracks[0].album_id, Some(id));
    assert_eq!(store.track(tracks[0].id).unwrap().as_ref(), Some(&tracks[0]));

    let rows = store.album_rows(Some(library.id)).unwrap();
    let row = &rows[0];
    assert_eq!((row.artist.as_str(), row.year, row.track_count, row.disc_count), ("Foxes", Some(2003), 3, 2));
    assert_eq!((row.duration_seconds, row.size, row.lossless, row.formats.len()), (180, 3000, false, 2));
    let folder = stored.files.iter().find(|file| file.path.ends_with("folder.jpg")).unwrap();
    assert_eq!(row.cover.unwrap().file_id, folder.id, "media servers prefer it");
    assert_eq!(row.attention, [AttentionFlag::Unidentified, AttentionFlag::MissingNfo, AttentionFlag::IncompleteTags]);
    let artists = store.artist_rows(None).unwrap();
    assert_eq!((artists[0].album_count, artists[0].track_count, artists[0].has_folder), (1, 3, true));

    let known = store.known_files(library.id).unwrap();
    assert_eq!(known.iter().filter(|file| matches!(file.owners[..], [ItemRef::Track(_)])).count(), 3);
    assert_eq!(known.iter().filter(|file| file.owners == [ItemRef::Album(id)]).count(), 2);
}

#[test]
fn an_album_is_gone_with_its_last_track() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Songs", LibraryKind::Music);
    let foxes = store.save_artists(&[artist(&library, "Foxes", None)]).unwrap()[0];
    let tracks = vec![track(&library, "N/1.mp3", 1, 1, "MP3"), track(&library, "N/2.mp3", 1, 2, "MP3")];
    let id = store.save_albums(&[(album(&library, foxes, "N", Vec::new()), tracks)]).unwrap()[0];
    let files: Vec<_> = store.known_files(library.id).unwrap().iter().map(|file| file.id).collect();

    store.set_files_missing(&files[..1], true).unwrap();
    let row = &store.album_rows(None).unwrap()[0];
    assert_eq!((row.gone, row.track_count), (false, 1));

    store.set_files_missing(&files, true).unwrap();
    assert!(!store.tidy_music(library.id).unwrap(), "what was deleted can come back");
    let row = &store.album_rows(None).unwrap()[0];
    assert_eq!((row.gone, row.track_count, row.attention.as_slice()), (true, 2, &[AttentionFlag::MissingVideo][..]));
    assert!(store.stored_albums(library.id).unwrap()[0].is_gone);
    assert_eq!(store.artist_rows(None).unwrap(), []);
    assert_eq!(store.albums_of_tracks(library.id).unwrap().values().filter(|album| **album == Some(id)).count(), 2);

    // Another album took its path, so nothing is known of its files any more.
    let mut howl = album(&library, foxes, "M", Vec::new());
    howl.metadata.title = "Howl".to_owned();
    store.save_albums(&[(howl, vec![track(&library, "M/1.mp3", 1, 1, "MP3")])]).unwrap();
    store.move_file(library.roots[0].id, Path::new("M"), Path::new("N")).unwrap();
    let gone: Vec<_> = store.stored_albums(library.id).unwrap().into_iter().map(|album| album.is_gone).collect();
    assert_eq!(gone, [true, false]);
}

#[test]
fn nothing_is_left_of_what_has_no_tracks() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Songs", LibraryKind::Music);
    let root = library.roots[0].id;
    let foxes = store.save_artists(&[artist(&library, "Foxes", None)]).unwrap()[0];
    let tracks = vec![track(&library, "N/1.mp3", 1, 1, "MP3")];
    let id = store.save_albums(&[(album(&library, foxes, "N", Vec::new()), tracks)]).unwrap()[0];

    // The folder turns out to hold tracks of several albums.
    store.save_loose_tracks(&store.tracks(id).unwrap()).unwrap();
    store.save_files_of_nobody(&[file(&library, "artist.nfo", FileRole::Nfo)]).unwrap();
    assert_eq!(store.loose_tracks(root).unwrap(), [PathBuf::from("N/1.mp3")]);
    assert!(store.tidy_music(library.id).unwrap());
    assert_eq!((store.album(id).unwrap(), store.artist(foxes).unwrap()), (None, None));

    let files: Vec<_> = store.known_files(library.id).unwrap().iter().map(|file| file.id).collect();
    assert_eq!(files.len(), 2);
    store.set_files_missing(&files, true).unwrap();
    store.tidy_music(library.id).unwrap();
    assert_eq!(store.known_files(library.id).unwrap(), []);
}

#[test]
fn only_damaged_tracks_in_the_folders_are_forgotten() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Songs", LibraryKind::Music);
    let paths = ["1.mp3", "A/1.mp3", "A/2.mp3", "AB/1.mp3"];
    let mut tracks = paths.map(|path| track(&library, path, 1, 1, "MP3"));
    for damaged in [0, 2, 3] {
        tracks[damaged].audio = None;
    }
    store.save_loose_tracks(&tracks).unwrap();
    let forgotten = |folders: Option<&[PathBuf]>| {
        store.forget_damaged_tracks(library.roots[0].id, folders).unwrap();
        let files = store.known_files(library.id).unwrap().into_iter().filter(|file| file.modified == Timestamp(0));
        let mut files: Vec<_> = files.map(|file| file.path.display().to_string()).collect();
        files.sort();
        files
    };
    assert_eq!(forgotten(Some(&["A".into()])), ["A/2.mp3"]);
    assert_eq!(forgotten(Some(&["".into()])), ["1.mp3", "A/2.mp3"]);
    assert_eq!(forgotten(None), ["1.mp3", "A/2.mp3", "AB/1.mp3"]);
}

#[test]
fn only_the_nfo_that_media_servers_read_counts() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Songs", LibraryKind::Music);
    let foxes = store.save_artists(&[artist(&library, "Foxes", None)]).unwrap()[0];
    let save = |folder: &str, nfo: &str| {
        let files = vec![file(&library, &format!("{folder}/{nfo}"), FileRole::Nfo)];
        let tracks = vec![track(&library, &format!("{folder}/1.mp3"), 1, 1, "MP3")];
        store.save_albums(&[(album(&library, foxes, folder, files), tracks)]).unwrap();
    };
    save("A", "foxes-dawn.nfo");
    save("B", "Album.NFO");
    let mut rows = store.album_rows(None).unwrap();
    rows.sort_by(|a, b| a.home.folder.cmp(&b.home.folder));
    let lacks = rows.iter().map(|row| row.attention.contains(&AttentionFlag::MissingNfo));
    assert_eq!(lacks.collect::<Vec<_>>(), [true, false]);
}

#[test]
fn only_what_can_be_cured_needs_attention() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Songs", LibraryKind::Music);
    let various = store.save_artists(&[artist(&library, VARIOUS_ARTISTS, None)]).unwrap()[0];
    let foxes = store.save_artists(&[artist(&library, "Foxes", None)]).unwrap()[0];
    let id = |provider| ExternalId { provider, value: "x".to_owned() };
    let mut one = album(&library, various, "A", Vec::new());
    one.metadata.ids = vec![id(Provider::MusicBrainzArtist)];
    let mut two = album(&library, foxes, "B", Vec::new());
    two.metadata.ids = vec![id(Provider::MusicBrainzReleaseGroup)];
    let tracks = |path: &str| vec![track(&library, path, 1, 1, "MP3")];
    store.save_albums(&[(one, tracks("A/1.mp3")), (two, tracks("B/1.mp3"))]).unwrap();

    let mut rows = store.album_rows(None).unwrap();
    rows.sort_by(|a, b| a.home.folder.cmp(&b.home.folder));
    assert!(rows[0].attention.contains(&AttentionFlag::Unidentified));
    assert!(!rows[1].attention.contains(&AttentionFlag::Unidentified));
    let mut artists = store.artist_rows(None).unwrap();
    artists.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(artists[0].attention, [AttentionFlag::Unidentified], "no folder, no place for images");
    assert_eq!(artists[1].attention, []);
}

#[test]
fn matches_wait_for_the_next_start_until_they_are_done() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Songs", LibraryKind::Music);
    let artist_id = store.save_artists(&[artist(&library, "Foxes", None)]).unwrap()[0];
    let tracks = vec![track(&library, "Foxes/1.mp3", 1, 1, "MP3")];
    let albums = [("Foxes/A", tracks.clone()), ("Foxes/B", vec![track(&library, "Foxes/2.mp3", 1, 1, "MP3")])]
        .map(|(path, tracks)| (album(&library, artist_id, path, Vec::new()), tracks));
    let ids = store.save_albums(&albums).unwrap();
    let [first, second, of_artist] = [ItemRef::Album(ids[0]), ItemRef::Album(ids[1]), ItemRef::Artist(artist_id)];

    store.add_waiting_matches(&[second, first, of_artist, ItemRef::Album(AlbumId(99))], "a").unwrap();
    store.add_waiting_matches(&[first], "b").unwrap();
    store.remove_waiting_matches(&[second]).unwrap();
    let waiting = [(library.id, first, "b".to_owned()), (library.id, of_artist, "a".to_owned())];
    assert_eq!(store.waiting_matches().unwrap(), waiting);
    store.remove_items(&[first]).unwrap();
    assert_eq!(store.waiting_matches().unwrap().len(), 1);

    store.set_music_needs_review(second, true).unwrap();
    store.set_music_needs_review(of_artist, true).unwrap();
    // Saving the album again leaves the mark alone.
    store.save_albums(&[(store.album(ids[1]).unwrap().unwrap(), store.tracks(ids[1]).unwrap())]).unwrap();
    assert!(store.needs_review(second).unwrap() && store.needs_review(of_artist).unwrap());
    assert!(store.album_rows(None).unwrap()[0].attention.contains(&AttentionFlag::NeedsReview));
    assert!(store.artist_rows(None).unwrap()[0].attention.contains(&AttentionFlag::NeedsReview));
}
