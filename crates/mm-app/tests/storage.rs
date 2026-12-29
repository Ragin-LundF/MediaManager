//! What the libraries take, and how full their drives are.
#![allow(clippy::unwrap_used, reason = "the lint's test exemption misses helpers")]

mod common;

use std::fs;

use common::{Fixture, fixture, wait};
use mm_app::FolderSpace;
use mm_domain::ids::LibraryId;
use mm_domain::library::LibraryKind;

fn space(fixture: &Fixture, library: LibraryId) -> FolderSpace {
    let libraries = wait(fixture.app.libraries()).unwrap();
    let root = libraries.into_iter().find(|it| it.id == library).unwrap().roots.remove(0);
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(fixture.app.folder_space(root))
}

#[test]
fn music_counts_its_tracks_and_the_others_their_videos() {
    let fixture = fixture();
    fixture.write("Movies/Heat (1995)/Heat.mkv", "a video");
    fixture.write("Movies/Heat (1995)/song.mp3", "not a video");
    // Belongs to no title, and takes space as well.
    fixture.write("Movies/Extras.and.more/what is it.mkv", "123");
    fixture.write("Music/Band/Album/1.mp3", "twelve bytes");
    fixture.write("Music/Band/Album/clip.mkv", "a video of the band");
    let movies = fixture.add_library("Movies", LibraryKind::Movies);
    let music = fixture.add_library("Music", LibraryKind::Music);
    fixture.scan(movies);
    fixture.scan(music);
    let stored = wait(fixture.app.stored_files()).unwrap();
    let found: Vec<_> = stored.iter().map(|it| (it.library, it.files, it.size)).collect();
    assert_eq!(found, [(movies, 2, 10), (music, 1, 12)]);
}

#[test]
fn a_folder_that_is_away_has_no_space() {
    let fixture = fixture();
    fixture.write("Movies/Heat (1995)/Heat.mkv", "a video");
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    assert!(matches!(space(&fixture, library), FolderSpace::Known(space) if space.free < space.total));

    fs::rename(fixture.path("Movies"), fixture.path("away")).unwrap();
    assert_eq!(space(&fixture, library), FolderSpace::NotConnected);
    // The scan notes that. Until the next one, a folder that is left where the drive was says nothing about the drive.
    fixture.finish(fixture.app.start_scan(library));
    fs::create_dir(fixture.path("Movies")).unwrap();
    assert_eq!(space(&fixture, library), FolderSpace::NotConnected);
}
