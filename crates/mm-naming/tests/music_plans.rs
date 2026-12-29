#![allow(clippy::unwrap_used, reason = "helper functions of tests")]

mod common;

use std::path::PathBuf;

use common::{Disk, conflicts, existing, file};
use mm_domain::ids::{AlbumId, ArtistId, LibraryId, RootId, Timestamp, TrackId};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockedFields;
use mm_domain::music::{Album, AlbumMetadata, Artist, ArtistMetadata, AudioFormat, Track, TrackTags, is_list};
use mm_domain::profile::RenameTemplates;
use mm_domain::rename::{ConflictReason, RenamePlan};
use mm_naming::plan::{AlbumToRename, ArtistPlace, plan_albums};

struct Record {
    album: Album,
    artist: Artist,
    tracks: Vec<Track>,
    place: ArtistPlace,
}

impl Record {
    fn at(mut self, place: ArtistPlace) -> Self {
        self.place = place;
        self
    }
}

fn own(folder: &str, is_whole: bool) -> ArtistPlace {
    ArtistPlace::Own { folder: folder.into(), is_whole }
}

/// `tracks`: disc, number, title and file; the files are relative to the folder.
fn record(id: i64, folder: &str, title: &str, tracks: &[(u32, u32, &str, &str)], files: &[&str]) -> Record {
    let artist = Artist {
        id: ArtistId(1),
        library_id: LibraryId(1),
        home: None,
        metadata: ArtistMetadata { name: "The Foxes".to_owned(), ..ArtistMetadata::default() },
        locked: LockedFields::default(),
        added: Timestamp(0),
        files: Vec::new(),
    };
    let album = Album {
        id: AlbumId(id),
        library_id: LibraryId(1),
        artist_id: artist.id,
        root_id: RootId(1),
        folder: folder.into(),
        metadata: AlbumMetadata { title: title.to_owned(), year: Some(2001), ..AlbumMetadata::default() },
        locked: LockedFields::default(),
        tag_problems: Vec::new(),
        added: Timestamp(0),
        files: files.iter().map(|name| file(folder, name, LibraryKind::Music)).collect(),
    };
    let tracks = tracks.iter().map(|(disc, number, title, path)| Track {
        id: TrackId::NEW,
        album_id: Some(album.id),
        root_id: RootId(1),
        disc: (*disc > 0).then_some(*disc),
        number: Some(*number),
        title: (*title).to_owned(),
        tags: TrackTags { title: Some((*title).to_owned()), number: Some(*number), ..TrackTags::default() },
        audio: Some(AudioFormat {
            name: "FLAC".to_owned(),
            lossless: true,
            duration_seconds: 60,
            bitrate: None,
            sample_rate: None,
            bit_depth: None,
            channels: None,
        }),
        files: vec![file(folder, path, LibraryKind::Music)],
    });
    Record { tracks: tracks.collect(), album, artist, place: ArtistPlace::Unclear }
}

fn rename(records: &[Record], others: &[&str]) -> (RenamePlan, Disk) {
    rename_by(&RenameTemplates::default(), records, others)
}

fn rename_by(templates: &RenameTemplates, records: &[Record], others: &[&str]) -> (RenamePlan, Disk) {
    let albums: Vec<_> = records
        .iter()
        .map(|record| AlbumToRename {
            album: &record.album,
            artist: &record.artist,
            tracks: &record.tracks,
            place: record.place.clone(),
            has_list: record.album.files.iter().any(|file| is_list(&file.path.to_string_lossy())),
        })
        .collect();
    let folders: Vec<_> =
        records.iter().map(|record| (record.album.id, RootId(1), record.album.folder.as_path())).collect();
    let plan =
        plan_albums(&albums, templates, existing(others), &folders, &mm_scan::music::is_clear_name, &|_, _| false)
            .unwrap();
    let files = records
        .iter()
        .flat_map(|record| record.tracks.iter().flat_map(|track| &track.files).chain(&record.album.files))
        .filter(|file| !file.missing)
        .map(|file| file.path.clone());
    let mut disk = Disk::with(files.chain(others.iter().map(PathBuf::from)));
    disk.run_plan(&plan);
    (plan, disk)
}

#[test]
fn an_album_moves_with_everything_in_it() {
    let tracks = [(1, 1, "Who? What: Now", "CD 1 (Live)/a.flac"), (2, 1, "Two", "CD 2/a.flac")];
    let files = ["album.nfo", "folder.jpg", "CD 1 (Live)/a.lrc", "CD 1 (Live)/a.b.lrc"];
    let records = [record(1, "Rock/Foxes/one", "One", &tracks, &files).at(own("Rock/Foxes", true))];
    let (plan, disk) = rename(&records, &["Rock/Foxes/one/rip.log", "Rock/Foxes/artist.nfo"]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(
        disk.files(),
        [
            "Rock/The Foxes/artist.nfo",
            "Rock/The Foxes/One (2001)/album.nfo",
            "Rock/The Foxes/One (2001)/CD 1 (Live)/01 - Who What - Now.b.lrc",
            "Rock/The Foxes/One (2001)/CD 1 (Live)/01 - Who What - Now.flac",
            "Rock/The Foxes/One (2001)/CD 1 (Live)/01 - Who What - Now.lrc",
            "Rock/The Foxes/One (2001)/CD 2/01 - Two.flac",
            "Rock/The Foxes/One (2001)/folder.jpg",
            "Rock/The Foxes/One (2001)/rip.log",
        ]
    );
}

#[test]
fn the_folder_of_an_artist_only_changes_when_it_is_clear() {
    let one = |folder: &str, place| record(1, folder, "One", &[(0, 1, "A", "01 - A.flac")], &[]).at(place);
    let cases = [
        // Others stay in it.
        (one("Rock/Foxes/one", own("Rock/Foxes", false)), "Rock/Foxes/One (2001)"),
        (one("Rock/Foxes/Live/one", own("Rock/Foxes", true)), "Rock/The Foxes/Live/One (2001)"),
        (one("Rock/one", ArtistPlace::Missing), "Rock/The Foxes/One (2001)"),
        (one("one", ArtistPlace::Missing), "The Foxes/One (2001)"),
        (one("Rock/one", ArtistPlace::Beside("Rock/Foxes".into())), "Rock/Foxes/One (2001)"),
        (one("Foxes, The/one", ArtistPlace::Unclear), "Foxes, The/One (2001)"),
        // The album is in the folder with the name of the artist.
        (one("Rock/The Foxes", ArtistPlace::Missing), "Rock/The Foxes/One (2001)"),
    ];
    for (record, expected) in cases {
        let from = record.album.folder.clone();
        let (plan, disk) = rename(&[record], &[]);
        assert_eq!(conflicts(&plan), [], "{from:?}");
        assert_eq!(disk.files(), [format!("{expected}/01 - A.flac")], "{from:?}");
    }
}

#[test]
fn discs_in_one_folder_stay_apart() {
    let tracks = [(1, 1, "A", "a.flac"), (2, 1, "A", "b.flac"), (3, 1, "A", "CD 3/a.flac")];
    let (plan, disk) = rename(&[record(1, "one", "One", &tracks, &[])], &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(disk.files(), ["One (2001)/1-01 - A.flac", "One (2001)/2-01 - A.flac", "One (2001)/CD 3/01 - A.flac"]);
}

#[test]
fn a_track_keeps_a_name_that_says_more_than_its_tags() {
    let mut album = record(1, "One (2001)", "One", &[(0, 1, "01 a", "01 a.flac"), (0, 2, "B", "b.flac")], &[]);
    album.tracks[0].tags.title = None;
    let (_, disk) = rename(&[album], &[]);
    assert_eq!(disk.files(), ["One (2001)/01 a.flac", "One (2001)/02 - B.flac"]);

    // The cue sheet has the names in it.
    let album = record(1, "one", "One", &[(0, 1, "A", "a.flac")], &["Foxes.CUE"]);
    let (_, disk) = rename(&[album], &[]);
    assert_eq!(disk.files(), ["One (2001)/a.flac", "One (2001)/Foxes.CUE"]);
}

#[test]
fn what_would_get_one_name_or_is_unclear_stays() {
    let track: &[_] = &[(0, 1, "A", "a.flac")];
    let twins: &[_] = &[(0, 1, "A", "a.flac"), (0, 1, "a", "b.flac")];
    let long = "x".repeat(180);
    let cases = [
        (vec![record(1, "a", "One", track, &[]), record(2, "b", "ONE", track, &[])], ConflictReason::DuplicateTarget),
        (vec![record(1, "a", "One", twins, &[])], ConflictReason::DuplicateTarget),
        (vec![record(1, "a", "...", track, &[])].into_iter().map(without_year).collect(), ConflictReason::EmptyName),
        (vec![record(1, "[2001] Vol. 3", "Vol. 3", track, &[])], ConflictReason::MisleadingName),
        (vec![record(1, "a", "@home", track, &[])], ConflictReason::MisleadingName),
        (
            vec![record(1, "a", "Live", track, &[])].into_iter().map(without_year).collect(),
            ConflictReason::MisleadingName,
        ),
        (vec![record(1, "a", "One", track, &[]).at(ArtistPlace::NotOneAlbum)], ConflictReason::NotOneAlbum),
        (vec![record(1, &["x"; 6].map(|_| long.as_str()).join("/"), "One", track, &[])], ConflictReason::PathTooLong),
    ];
    let nested = vec![
        record(1, "a", "One", track, &[]).at(ArtistPlace::Missing),
        record(2, "The Foxes", "Two", &[], &[]).at(ArtistPlace::NotOneAlbum),
    ];
    // It would get into the album with the name of the artist.
    for (records, reason) in cases.into_iter().chain([(nested, ConflictReason::NotOneAlbum)]) {
        let before = Disk::with(records.iter().flat_map(|record| {
            record.tracks.iter().flat_map(|track| track.files.iter().map(|file| file.path.clone()))
        }));
        let (plan, disk) = rename(&records, &[]);
        assert_ne!(plan.items, []);
        assert!(
            plan.items.iter().all(|item| item.conflicts.iter().any(|conflict| conflict.reason == reason)),
            "{plan:?}"
        );
        assert_eq!(disk.files(), before.files(), "{reason:?}");
    }
    let (plan, _) = rename(&[record(1, "a", "One", track, &[])], &["One (2001)/other.txt"]);
    assert_eq!(conflicts(&plan), [("One (2001)".to_owned(), ConflictReason::TargetExists)]);
}

fn without_year(mut record: Record) -> Record {
    record.album.metadata.year = None;
    record
}

#[test]
fn right_names_stay_in_any_spelling_of_the_accents() {
    let mut album = record(1, "Mu\u{308}de (2001)", "Müde", &[(0, 1, "Ä", "01 - A\u{308}.flac")], &[]);
    assert_eq!(rename(std::slice::from_ref(&album), &[]).0.items, []);
    album.album.metadata.title = "müde".to_owned();
    let (plan, disk) = rename(&[album], &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(disk.files(), ["müde (2001)/01 - A\u{308}.flac"]);
}

#[test]
fn an_album_takes_the_name_another_one_gives_up() {
    let track: &[_] = &[(0, 1, "A", "01 - A.flac")];
    let records = [record(1, "Two (2001)", "One", track, &[]), record(2, "One (2001)", "Two", track, &["x.jpg"])];
    let (plan, disk) = rename(&records, &[]);
    assert_eq!(conflicts(&plan), []);
    assert_eq!(disk.files(), ["One (2001)/01 - A.flac", "Two (2001)/01 - A.flac", "Two (2001)/x.jpg"]);
}

#[test]
fn empty_templates_leave_the_names() {
    let templates = RenameTemplates {
        artist_folder: String::new(),
        album_folder: String::new(),
        track_file: String::new(),
        ..RenameTemplates::default()
    };
    let album = record(1, "Rock/a", "One", &[(0, 1, "A", "a.flac")], &[]).at(ArtistPlace::Missing);
    assert_eq!(rename_by(&templates, &[album], &[]).0.items, []);
}

#[test]
fn a_track_does_not_take_the_cover_or_the_nfo_along() {
    let tracks = [(0, 1, "Cover", "Cover.mp3"), (0, 2, "Album", "Album.mp3")];
    let files = ["cover.jpg", "album.nfo", "Cover.lrc"];
    let (_, disk) = rename(&[record(1, "One (2001)", "One", &tracks, &files)], &[]);
    let names = ["01 - Cover.lrc", "01 - Cover.mp3", "02 - Album.mp3", "album.nfo", "cover.jpg"];
    assert_eq!(disk.files(), names.map(|name| format!("One (2001)/{name}")));
}
