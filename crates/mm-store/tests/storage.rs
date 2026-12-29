//! What the files of each library take.
#![allow(clippy::unwrap_used, reason = "the lint's test exemption misses helpers")]

mod common;

use common::{file, fixture, info, movie, saved_library, show};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::library::LibraryKind;
use mm_domain::release::Resolution;
use mm_store::StoredFiles;

#[test]
fn videos_are_added_up_by_library_and_resolution() {
    let fixture = fixture();
    let library = saved_library(&fixture.store, "Films", LibraryKind::Mixed);
    let empty = saved_library(&fixture.store, "Empty", LibraryKind::Movies);
    let series = saved_library(&fixture.store, "Series", LibraryKind::Tv);
    let big: u64 = 90_000_000_000;
    let video = |path: &str, size, width, height| MediaFile {
        size,
        info: Some(info(width, height, &[], &["de"])),
        ..file(&library, path, FileRole::Video)
    };
    let with_size = |path: &str, role, size| MediaFile { size, ..file(&library, path, role) };
    let files = vec![
        video("a/a.mkv", big, 3840, 1600),
        video("a/b.mkv", 20, 1920, 1080),
        // Cropped, so another size, but the same resolution.
        video("a/c.mkv", 3, 1920, 800),
        with_size("a/not read.mkv", FileRole::Video, 400),
        MediaFile { missing: true, ..video("a/gone.mkv", 5000, 1920, 1080) },
        with_size("a/poster.jpg", FileRole::Artwork(ArtworkKind::Poster), 7000),
        with_size("a/trailer.mkv", FileRole::Trailer, 9000),
    ];
    fixture.store.save_movies(&[movie(&library, "A", files)]).unwrap();
    let ids = fixture.store.save_shows(&[show(&series, "Show", Vec::new())]).unwrap();
    // One file for two episodes counts once.
    let both = file(&series, "Show/S01E01E02.mkv", FileRole::Video);
    let episodes = [1, 2].map(|number| common::episode(ids[0], 1, number, vec![both.clone()]));
    fixture.store.save_episodes(&episodes).unwrap();

    let of = |library, resolution, files, size| StoredFiles { library, resolution, files, size };
    let stored = fixture.store.stored_files().unwrap();
    assert!(stored.iter().all(|stored| stored.library != empty.id));
    assert_eq!(
        stored,
        [
            of(library.id, Some(Resolution::P2160), 1, big),
            of(library.id, Some(Resolution::P1080), 2, 23),
            of(library.id, None, 1, 400),
            of(series.id, None, 1, 1000),
        ]
    );
}
