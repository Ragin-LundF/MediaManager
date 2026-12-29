//! Scans of music libraries, on a tree with categories, disc folders and tags as they are found in the wild.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

#[path = "../../mm-probe/tests/common/audio.rs"]
mod audio;
mod common;

use std::fs;

use audio::{flac, mp3};
use common::{Fixture, fixture, library, wait};
use mm_app::ScanFolder;
use mm_domain::ids::{LibraryId, TrackId};
use mm_domain::jobs::{ErrorCode, JobState};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockableField;
use mm_domain::music::{Album, TagProblem, Track, VARIOUS_ARTISTS};
use mm_domain::rows::{AlbumRow, ArtistRow, AttentionFlag};

/// Writes a track whose size is like no other.
fn track(fixture: &Fixture, path: &str, tags: &audio::Tags<'_>, frames: usize) {
    fixture.write_bytes(&format!("Music/{path}"), &mp3(tags, frames));
}

fn song<'a>(artist: &'a str, album: &'a str, number: &'a str) -> [(&'a str, &'a str); 3] {
    [("ARTIST", artist), ("ALBUM", album), ("TRACKNUMBER", number)]
}

const FOXES: &str = "[--Loud--]/[--Albums--]/Den Metal/Foxes";

fn tree() -> Fixture {
    let fixture = fixture();
    // Three discs whose tags have no disc number.
    for disc in 1..=3 {
        let album = format!("Long Night (Disc {disc})");
        for (number, more) in [("1", 1), ("2", 2)] {
            let path = format!("{FOXES}/[2003] Long Night/Disc {disc}/0{number} - Song.MP3");
            track(&fixture, &path, &song("Foxes", &album, number), 10 * disc + more);
        }
    }
    fixture.write(&format!("Music/{FOXES}/[2003] Long Night/folder.jpg"), "a cover");
    fixture.write(&format!("Music/{FOXES}/[2003] Long Night/Disc 1/01 - Song.lrc"), "la");
    let nfo = "<album><title>Long Night (Disc 1)</title><review>Loud.</review><year>2004</year></album>";
    fixture.write(&format!("Music/{FOXES}/[2003] Long Night/album.nfo"), nfo);
    let single = [&song("The Foxes", "Dawn", "1/1")[..], &[("ALBUMARTIST", "The Foxes"), ("DATE", "2006")]].concat();
    fixture.write_bytes(&format!("Music/{FOXES}/[2005] Dawn/01.flac"), &flac(&single, 60));
    fixture.write(&format!("Music/{FOXES}/artist.nfo"), "<artist><title>Foxes</title><formed>1988</formed></artist>");
    fixture.write(&format!("Music/{FOXES}/folder.jpg"), "a picture");
    // Jellyfin takes the categories for artists.
    fixture.write("Music/[--Loud--]/artist.nfo", "<artist><title>[--Loud--]</title></artist>");
    for (number, artist) in [("1", "Foxes"), ("2", "Wolves")] {
        track(
            &fixture,
            &format!("[--Loud--]/Den Hits/{number}.mp3"),
            &song(artist, "Den Hits", number),
            100 + number.len(),
        );
    }
    track(&fixture, "[--Loud--]/Wolves - Howl/01 Howl.mp3", &song("Wolves", "Howl", "1"), 120);
    track(&fixture, "[--Loud--]/one.mp3", &song("Bears", "Honey", "1"), 130);
    track(&fixture, "[--Loud--]/two.mp3", &song("Owls", "Moon", "1"), 131);
    fixture.write("Music/[--Loud--]/desktop.ini", "x");
    fixture
}

fn scanned() -> (Fixture, LibraryId) {
    let fixture = tree();
    let library = fixture.add_library("Music", LibraryKind::Music);
    let (state, errors) = fixture.scan(library);
    assert_eq!(state, JobState::Done);
    assert_eq!(errors, [("[--Loud--]/artist.nfo".to_owned(), ErrorCode::NotAnArtist)]);
    (fixture, library)
}

fn albums(fixture: &Fixture, library: LibraryId) -> Vec<AlbumRow> {
    let mut rows = wait(fixture.app.albums(Some(library))).unwrap();
    rows.sort_by(|a, b| a.title.cmp(&b.title));
    rows
}

fn artists(fixture: &Fixture, library: LibraryId) -> Vec<ArtistRow> {
    let mut rows = wait(fixture.app.artists(Some(library))).unwrap();
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    rows
}

fn album(fixture: &Fixture, library: LibraryId, title: &str) -> (Album, Vec<Track>) {
    let row = albums(fixture, library).into_iter().find(|album| album.title == title).unwrap();
    wait(fixture.app.album(row.id)).unwrap().unwrap()
}

fn titles(rows: &[AlbumRow]) -> Vec<&str> {
    rows.iter().map(|row| row.title.as_str()).collect()
}

/// Nothing at all is stored again.
fn assert_no_news(fixture: &Fixture, library: LibraryId) {
    let store = fixture.store();
    let state = || (store.known_files(library).unwrap(), albums(fixture, library), artists(fixture, library));
    let before = state();
    assert_eq!(fixture.scan(library), (JobState::Done, Vec::new()));
    let job = fixture.app.jobs().iter().map(|job| job.progress.id).max().unwrap();
    assert!(!fixture.app.jobs().iter().any(|entry| entry.progress.id == job && entry.has_news));
    assert_eq!(state(), before);
}

#[test]
fn a_copy_or_a_missing_disc_number_leaves_the_discs_as_they_are() {
    let fixture = fixture();
    let on = |path: &str, disc: &str, number: &str, frames| {
        let tags = [&song("Foxes", "Dawn", number)[..], &[("DISCNUMBER", disc)]].concat();
        let tags: Vec<_> = tags.into_iter().filter(|(_, value)| !value.is_empty()).collect();
        track(&fixture, path, &tags, frames);
    };
    for (disc, frames) in [("1", 10), ("2", 20), ("3", 30)] {
        for (number, more) in [("1", 1), ("2", 2)] {
            on(&format!("Copy/{disc}-{number}.mp3"), disc, number, frames + more);
        }
    }
    on("Copy/1-1 (1).mp3", "1", "1", 11);
    for (disc, number, frames) in [("1", "1", 41), ("1", "2", 42), ("", "3", 43)] {
        on(&format!("Gap/{number}.mp3"), disc, number, frames);
        on(&format!("Two/{number}.mp3"), disc, number, frames + 10);
    }
    on("Two/9.mp3", "2", "9", 60);
    let library = fixture.add_library("Music", LibraryKind::Music);
    assert_eq!(fixture.scan(library), (JobState::Done, Vec::new()));
    let found = |folder: &str| {
        let row = albums(&fixture, library).into_iter().find(|row| row.home.folder.ends_with(folder)).unwrap();
        let (_, tracks) = wait(fixture.app.album(row.id)).unwrap().unwrap();
        (tracks.iter().map(|track| track.disc).collect::<Vec<_>>(), row.tag_problems)
    };
    let discs = [1, 1, 1, 2, 2, 3, 3].map(Some).to_vec();
    assert_eq!(found("Copy"), (discs, vec![TagProblem::SameNumber]));
    assert_eq!(found("Gap"), (vec![Some(1); 3], Vec::new()));
    let last = vec![Some(1), Some(1), Some(2), None];
    assert_eq!(found("Two"), (last, vec![TagProblem::DiscUnknown]), "those without a disc come last");
    assert_no_news(&fixture, library);
}

#[test]
fn albums_artists_and_loose_tracks_are_told_apart() {
    let (fixture, library) = scanned();
    let rows = albums(&fixture, library);
    let shown: Vec<_> = rows
        .iter()
        .map(|row| (row.title.as_str(), row.artist.as_str(), row.year, row.disc_count, row.track_count))
        .collect();
    assert_eq!(
        shown,
        [
            ("Dawn", "Foxes", Some(2006), 1, 1),
            ("Den Hits", VARIOUS_ARTISTS, None, 1, 2),
            ("Howl", "Wolves", None, 1, 1),
            ("Long Night", "Foxes", Some(2004), 3, 6),
        ]
    );
    assert_eq!(rows[1].tag_problems, [TagProblem::AlbumArtist]);
    assert_eq!(rows[3].tag_problems, [TagProblem::DiscNotInTags]);
    assert!(rows[0].lossless && !rows[3].lossless);
    assert_eq!(
        rows[0].attention,
        [AttentionFlag::Unidentified, AttentionFlag::MissingNfo, AttentionFlag::MissingPoster]
    );
    assert_eq!(rows[3].attention, [AttentionFlag::Unidentified, AttentionFlag::IncompleteTags]);

    let (night, tracks) = album(&fixture, library, "Long Night");
    assert_eq!(night.metadata.review.as_deref(), Some("Loud."));
    let places: Vec<_> = tracks.iter().map(|track| (track.disc.unwrap(), track.number.unwrap())).collect();
    assert_eq!(places, [(1, 1), (1, 2), (2, 1), (2, 2), (3, 1), (3, 2)]);
    assert_eq!(tracks[0].files.len(), 2, "with its lyrics");

    let artists = artists(&fixture, library);
    let shown: Vec<_> =
        artists.iter().map(|row| (row.name.as_str(), row.album_count, row.has_folder, row.picture.is_some())).collect();
    assert_eq!(shown, [("Foxes", 2, true, true), (VARIOUS_ARTISTS, 1, false, false), ("Wolves", 1, false, false)]);
    let foxes = fixture.store().artist(artists[0].id).unwrap().unwrap();
    assert_eq!(foxes.metadata.formed.as_deref(), Some("1988"));

    let loose = wait(fixture.app.unassigned_videos(library)).unwrap();
    assert_eq!(loose, ["one.mp3", "two.mp3"].map(|name| fixture.path("Music/[--Loud--]").join(name)));
    assert_no_news(&fixture, library);
}

#[test]
fn a_moved_album_keeps_its_data() {
    let (fixture, library) = scanned();
    let (mut before, tracks) = album(&fixture, library, "Long Night");
    before.metadata.genres = vec!["Den".to_owned()];
    before.locked.fields.insert(LockableField::Genres);
    fixture.store().save_albums(&[(before.clone(), tracks.clone())]).unwrap();

    fs::create_dir_all(fixture.path("Music/Other")).unwrap();
    fs::rename(fixture.path(&format!("Music/{FOXES}/[2003] Long Night")), fixture.path("Music/Other/Night")).unwrap();
    assert_eq!(fixture.scan(library), (JobState::Done, Vec::new()));
    let (after, moved) = album(&fixture, library, "Long Night");
    assert_eq!((after.id, after.added, after.folder.to_str()), (before.id, before.added, Some("Other/Night")));
    assert_eq!(after.metadata, before.metadata);
    let ids = |tracks: &[Track]| tracks.iter().map(|track| track.id).collect::<Vec<TrackId>>();
    assert_eq!(ids(&moved), ids(&tracks));
    assert_eq!(albums(&fixture, library).len(), 4);
    assert_no_news(&fixture, library);
}

#[test]
fn a_deleted_album_is_gone_until_it_comes_back() {
    let (fixture, library) = scanned();
    let folder = fixture.path("Music/[--Loud--]/Wolves - Howl");
    fs::rename(&folder, fixture.path("away")).unwrap();
    assert_eq!(fixture.scan(library), (JobState::Done, Vec::new()));
    let gone: Vec<_> = albums(&fixture, library).into_iter().filter(|album| album.gone).collect();
    assert_eq!(titles(&gone), ["Howl"]);
    assert_eq!(gone[0].attention, [AttentionFlag::MissingVideo]);
    assert!(artists(&fixture, library).iter().all(|artist| artist.name != "Wolves"));
    assert_no_news(&fixture, library);

    fs::rename(fixture.path("away"), &folder).unwrap();
    fixture.scan(library);
    assert_eq!(album(&fixture, library, "Howl").0.id, gone[0].id);
    assert!(albums(&fixture, library).iter().all(|album| !album.gone));
}

#[test]
fn an_offline_root_changes_nothing() {
    let (fixture, library) = scanned();
    let known = fixture.store().known_files(library).unwrap();
    fs::rename(fixture.path("Music"), fixture.path("away")).unwrap();
    for has_mount_point in [false, true] {
        if has_mount_point {
            fs::create_dir(fixture.path("Music")).unwrap();
        }
        let (state, errors) = fixture.scan(library);
        assert_eq!((state, errors[0].1), (JobState::Done, ErrorCode::NotFound));
        assert_eq!(fixture.store().known_files(library).unwrap(), known);
        let rows = albums(&fixture, library);
        assert!(rows.iter().all(|row| !row.gone && row.attention.contains(&AttentionFlag::MissingVideo)));
    }
    fs::remove_dir(fixture.path("Music")).unwrap();
    fs::rename(fixture.path("away"), fixture.path("Music")).unwrap();
    assert_eq!(fixture.scan(library), (JobState::Done, Vec::new()));
    assert!(albums(&fixture, library).iter().all(|row| !row.attention.contains(&AttentionFlag::MissingVideo)));
}

#[test]
fn a_damaged_file_is_reported_once() {
    let fixture = fixture();
    track(&fixture, "Foxes/Dawn/1.mp3", &song("Foxes", "Dawn", "1"), 10);
    fixture.write_bytes("Music/Foxes/Dawn/2.flac", &flac(&song("Foxes", "Dawn", "2"), 60)[..60]);
    fixture.write("Music/Foxes/Dawn/3.mp3", "");
    fixture.write("Music/Foxes/Dawn/4.wma", "nobody can read this");
    let library = fixture.add_library("Music", LibraryKind::Music);
    let (state, errors) = fixture.scan(library);
    let damaged = |name: &str| (format!("Foxes/Dawn/{name}"), ErrorCode::InvalidData);
    assert_eq!((state, errors), (JobState::Done, vec![damaged("2.flac"), damaged("3.mp3")]));
    let (_, tracks) = album(&fixture, library, "Dawn");
    let readable: Vec<_> = tracks.iter().map(|track| (track.number, track.audio.is_some())).collect();
    assert_eq!(readable, [(Some(1), true), (Some(2), false), (Some(3), false), (Some(4), false)]);
    assert_no_news(&fixture, library);
}

#[test]
fn new_tags_count_where_nobody_said_otherwise() {
    let (fixture, library) = scanned();
    let (mut before, tracks) = album(&fixture, library, "Dawn");
    before.metadata.year = Some(1999);
    fixture.store().save_albums(&[(before.clone(), tracks)]).unwrap();
    let tags = [&song("Foxes", "Dawn Again", "1")[..], &[("DATE", "2010"), ("GENRE", "Rock")]].concat();
    fixture.write_bytes(&format!("Music/{FOXES}/[2005] Dawn/01.flac"), &flac(&tags, 61));
    fixture.scan(library);
    let (after, _) = album(&fixture, library, "Dawn Again");
    assert_eq!((after.id, after.metadata.year), (before.id, Some(1999)), "the year was corrected by hand");
    assert_eq!(after.metadata.genres, ["Rock"]);
}

#[test]
fn a_scan_of_one_folder_finds_the_same_as_a_whole_one() {
    let (fixture, library) = scanned();
    let disc = format!("{FOXES}/[2003] Long Night/Disc 3");
    track(&fixture, &format!("{disc}/03 - Song.mp3"), &song("Foxes", "Long Night (Disc 3)", "3"), 77);
    track(&fixture, "[--Loud--]/three.mp3", &song("Owls", "Moon", "2"), 78);
    let folder = ScanFolder { path: fixture.path(&format!("Music/{disc}")), is_loose: false };
    let job = fixture.app.start_folder_scan(library, vec![folder]);
    assert_eq!(fixture.finish(job), []);
    let rows = albums(&fixture, library);
    assert_eq!((rows.len(), rows[3].track_count, rows[3].disc_count), (4, 7, 3));
    assert_eq!(wait(fixture.app.unassigned_videos(library)).unwrap().len(), 3, "new files above it count as well");

    fixture.scan(library);
    assert_eq!(albums(&fixture, library), rows);
    assert_eq!(wait(fixture.app.unassigned_videos(library)).unwrap().len(), 3);
}

#[test]
fn an_album_of_loose_tracks_can_come_and_go() {
    let fixture = fixture();
    track(&fixture, "Mix/1.mp3", &song("Foxes", "Dawn", "1"), 10);
    track(&fixture, "Mix/2.mp3", &song("Foxes", "Dawn", "2"), 11);
    fixture.write("Music/Mix/cover.jpg", "a cover");
    let library = fixture.add_library("Music", LibraryKind::Music);
    fixture.scan(library);
    assert_eq!(titles(&albums(&fixture, library)), ["Dawn"]);

    // Beside other albums the tracks are still one, but a track of another makes them loose.
    track(&fixture, "Mix/Howl/1.mp3", &song("Wolves", "Howl", "1"), 12);
    fixture.scan(library);
    assert_eq!(titles(&albums(&fixture, library)), ["Dawn", "Howl"]);
    track(&fixture, "Mix/3.mp3", &song("Bears", "Honey", "1"), 13);
    fixture.scan(library);
    assert_eq!(titles(&albums(&fixture, library)), ["Howl"]);
    assert_eq!(wait(fixture.app.unassigned_videos(library)).unwrap().len(), 3);
    assert_no_news(&fixture, library);

    fs::remove_file(fixture.path("Music/Mix/3.mp3")).unwrap();
    fixture.scan(library);
    assert_eq!(titles(&albums(&fixture, library)), ["Dawn", "Howl"]);
    assert_eq!(wait(fixture.app.unassigned_videos(library)).unwrap(), Vec::<std::path::PathBuf>::new());
    assert_no_news(&fixture, library);
}

#[test]
fn an_artist_in_two_folders_is_one() {
    let fixture = fixture();
    for (root, album, frames) in [("A/Foxes", "Dawn", 10), ("B/The Foxes", "Dusk", 11)] {
        fixture.write_bytes(&format!("{root}/{album}/1.mp3"), &mp3(&song("Foxes", album, "1"), frames));
        fixture.write(&format!("{root}/artist.nfo"), "<artist><title>The Foxes</title></artist>");
    }
    let music = library("Music", LibraryKind::Music, &[&fixture.path("A"), &fixture.path("B")]);
    let library = wait(fixture.app.save_library(music)).unwrap();
    assert_eq!(fixture.scan(library), (JobState::Done, Vec::new()));
    let rows = artists(&fixture, library);
    assert_eq!((rows.len(), rows[0].name.as_str(), rows[0].album_count), (1, "The Foxes", 2));
    assert_no_news(&fixture, library);

    // An album that moves to the other drive is still the same.
    let dawn = album(&fixture, library, "Dawn").0;
    fs::rename(fixture.path("A/Foxes/Dawn"), fixture.path("B/The Foxes/Dawn")).unwrap();
    fixture.scan(library);
    let moved = album(&fixture, library, "Dawn").0;
    assert_eq!((moved.id, moved.root_id == dawn.root_id), (dawn.id, false));
}
