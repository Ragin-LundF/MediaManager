//! Which files become an album, and what a second scan of a music library reports.
#![allow(clippy::unwrap_used, reason = "the lint's test exemption misses helpers")]

mod common;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use common::{Library, remember, role};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, KnownFile, KnownFolder};
use mm_domain::ids::RootId;
use mm_domain::library::LibraryKind;
use mm_scan::{Only, RootScan, ScanRequest, has_changes, scan_root};

/// Folder, disc folder and name of each track, and whether the tracks are loose.
type Shown<'a> = (&'a str, Vec<(Option<u8>, &'a str)>, bool);

fn albums(scan: &RootScan) -> Vec<Shown<'_>> {
    scan.albums
        .iter()
        .map(|album| {
            let tracks = album
                .tracks
                .iter()
                .map(|track| (track.audio.part, track.audio.path.file_name().unwrap().to_str().unwrap()));
            (album.folder.to_str().unwrap(), tracks.collect(), album.is_loose)
        })
        .collect()
}

#[test]
fn a_folder_with_tracks_is_an_album_and_discs_belong_to_it() {
    let library = Library::new(
        LibraryKind::Music,
        &[
            "[Rock]/artist.nfo",
            "[Rock]/Foxes/artist.nfo",
            "[Rock]/Foxes/folder.jpg",
            "[Rock]/Foxes/[2001] One/01.MP3",
            "[Rock]/Foxes/[2001] One/01.lrc",
            "[Rock]/Foxes/[2001] One/01.txt",
            "[Rock]/Foxes/[2001] One/info.txt",
            "[Rock]/Foxes/[2001] One/clip.mp4",
            "[Rock]/Foxes/[2001] One/cover.jpg",
            "[Rock]/Foxes/[2001] One/album.nfo",
            "[Rock]/Foxes/[2001] One/Scans/cover.jpg",
            "[Rock]/Foxes/[2001] One/extrafanart/a.jpg",
            "[Rock]/Foxes/[2003] Two/CD1/1.flac",
            "[Rock]/Foxes/[2003] Two/CD1/folder.jpg",
            "[Rock]/Foxes/[2003] Two/cd 2 (Bonus)/1.flac",
            "[Rock]/Foxes/[2003] Two/Part 3/1.flac",
            "[Rock]/Wolves - Three/1.ogg",
            "[Rock]/Wolves - Three/#recycle/2.ogg",
            "Series/Vol. 1/a.mp3",
            "Series/Extras/b.mp3",
            "Empty/readme.txt",
        ],
    );
    let scan = library.scan(&[]);
    assert_eq!(
        albums(&scan),
        [
            ("Series/Extras", vec![(None, "b.mp3")], false),
            ("Series/Vol. 1", vec![(None, "a.mp3")], false),
            ("[Rock]/Foxes/[2001] One", vec![(None, "01.MP3")], false),
            ("[Rock]/Foxes/[2003] Two", vec![(Some(1), "1.flac"), (Some(3), "1.flac"), (Some(2), "1.flac")], false),
            ("[Rock]/Wolves - Three", vec![(None, "1.ogg")], false),
        ]
    );
    let one = &scan.albums[2];
    assert_eq!(one.tracks[0].lyrics.len(), 2);
    let is = |path: &str| role(&one.files, &format!("[Rock]/Foxes/[2001] One/{path}"));
    assert_eq!(is("cover.jpg"), &FileRole::Artwork(ArtworkKind::Poster));
    assert_eq!(is("album.nfo"), &FileRole::Nfo);
    assert_eq!(is("extrafanart/a.jpg"), &FileRole::Artwork(ArtworkKind::Extrafanart));
    for other in ["info.txt", "clip.mp4", "Scans/cover.jpg"] {
        assert_eq!(is(other), &FileRole::Other, "{other}");
    }
    assert_eq!(role(&scan.albums[3].files, "[Rock]/Foxes/[2003] Two/CD1/folder.jpg"), &FileRole::Other);

    let folders: Vec<_> =
        scan.folders.iter().map(|group| (group.folder.to_str().unwrap(), group.files.len())).collect();
    assert_eq!(folders, [("", 1), ("[Rock]", 1), ("[Rock]/Foxes", 2)]);
}

#[test]
fn loose_tracks_are_marked() {
    let files = ["a.mp3", "Mix/b.mp3", "Mix/b.lrc", "Mix/cover.jpg", "Mix/note.txt", "Mix/Album/c.mp3", "CD1/d.mp3"];
    let scan = Library::new(LibraryKind::Music, &files).scan(&[]);
    assert_eq!(
        albums(&scan),
        [
            ("", vec![(None, "a.mp3")], true),
            ("CD1", vec![(None, "d.mp3")], false),
            ("Mix", vec![(None, "b.mp3")], true),
            ("Mix/Album", vec![(None, "c.mp3")], false),
        ]
    );
    let mix = &scan.albums[2];
    assert_eq!((mix.tracks[0].lyrics.len(), mix.files.len()), (1, 0));
    assert_eq!(scan.folders.len(), 1, "the cover may show an artist");
}

#[test]
fn only_albums_with_changes_are_reported_again() {
    let library = Library::new(
        LibraryKind::Music,
        &["X/One/Disc 1/1.mp3", "X/One/Disc 2/1.mp3", "X/One/folder.jpg", "X/Two/1.mp3"],
    );
    let known = remember(&library.scan(&[]));
    let folders = ["X/One", "X/Two"].map(folder_of_album);
    let again = library.scan_with(&known, &folders);
    assert_eq!((again.albums.len(), again.folders.len(), again.missing.len()), (0, 0, 0));

    library.write("X/One/Disc 2/2.opus", "");
    assert!(is_changed(&library, &known, "X/One/Disc 2/2.opus"));
    let again = library.scan_with(&known, &folders);
    assert_eq!(again.albums.len(), 1);
    assert_eq!(again.albums[0].tracks.len(), 3);

    // Reading one disc takes the whole album into account.
    let part = scan_part(&library, &known, "X/One/Disc 2");
    assert_eq!(part.albums, again.albums);

    let again = library.scan_with(&known, &folders[..1]);
    assert_eq!(again.albums.len(), 2, "one is not an album of the library yet");

    std::fs::remove_dir_all(library.path("X/Two")).unwrap();
    let again = library.scan(&known);
    assert_eq!(again.missing.len(), 1);
}

#[test]
fn lyrics_count_as_news_and_other_files_do_not() {
    let library = Library::new(LibraryKind::Music, &["X/One/1.mp3"]);
    let known = remember(&library.scan(&[]));
    library.write("X/One/1.txt", "");
    library.write("X/One/desktop.ini", "");
    assert!(is_changed(&library, &known, "X/One/1.txt"));
    assert!(!is_changed(&library, &known, "X/One/desktop.ini"));
}

#[test]
fn files_that_belong_to_no_album_are_known_as_well() {
    let paths = ["Mix/album.nfo", "Mix/Photos/a.jpg", "Mix/One/1.mp3", "Mix/Two/1.mp3", "Foxes/Photos/b.jpg"];
    let library = Library::new(LibraryKind::Music, &paths);
    let known = remember(&library.scan(&[]));
    for path in paths {
        assert!(!is_changed(&library, &known, path), "{path}");
    }
}

fn folder_of_album(folder: &str) -> KnownFolder {
    KnownFolder { root_id: RootId(1), folder: folder.into(), is_show: false }
}

fn scan_part(library: &Library, known: &[KnownFile], folder: &str) -> RootScan {
    let folders = [PathBuf::from(folder)];
    let only = Some(Only { folders: &folders, unassigned: &[] });
    let albums = ["X/One", "X/Two"].map(folder_of_album);
    scan_root(&ScanRequest { only, folders: &albums, ..request(library, known) }, &AtomicBool::new(false), &|_| {})
        .unwrap()
}

fn is_changed(library: &Library, known: &[KnownFile], path: &str) -> bool {
    has_changes(&request(library, known), &[], &[PathBuf::from(path)], &AtomicBool::new(false))
}

fn request<'a>(library: &'a Library, known: &'a [KnownFile]) -> ScanRequest<'a> {
    let (kind, root) = (library.kind, &library.root);
    ScanRequest { kind, root, known, folders: &[], bad_words: &[], skipped_folders: &[], only: None }
}
