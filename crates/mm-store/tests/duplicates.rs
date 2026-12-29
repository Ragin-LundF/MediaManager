//! What is there more than once: movies, versions of a movie, and versions of an episode.

#![allow(clippy::unwrap_used, reason = "test helpers may panic too")]

mod common;

use common::{episode, file, fixture, id, movie, saved_library, show};
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::ItemRef;
use mm_domain::library::{Library, LibraryKind};
use mm_domain::metadata::Provider;
use mm_domain::rows::VideosRow;
use mm_domain::tv::{EpisodeNumber, EpisodeOrder};

fn videos(library: &Library, names: &[&str]) -> Vec<MediaFile> {
    names.iter().map(|name| file(library, name, FileRole::Video)).collect()
}

fn shown(rows: &[VideosRow]) -> Vec<(String, usize)> {
    rows.iter().map(|row| (row.name.clone(), row.videos.len())).collect()
}

#[test]
fn movies_and_their_versions_are_told_apart() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Movies", LibraryKind::Movies);
    let mut two = movie(&library, "Salt Road", videos(&library, &["a/one.mkv", "a/two.mkv"]));
    two.metadata.year = Some(1998);
    two.files.push(file(&library, "a/one.srt", FileRole::Other));
    let mut half = movie(&library, "Tin Moon", videos(&library, &["b/one.mkv", "b/gone.mkv"]));
    half.files[1].missing = true;
    let hidden = movie(&library, "Up River", videos(&library, &["c/one.mkv", "c/two.mkv"]));
    let mut copies =
        ["d", "e"].map(|folder| movie(&library, "Wide Sky", videos(&library, &[&format!("{folder}/x.mkv")])));
    for copy in &mut copies {
        copy.metadata.ids = vec![id(Provider::Tmdb, "7")];
    }
    let ids = store.save_movies(&[vec![two, half, hidden], copies.to_vec()].concat()).unwrap();
    store.set_hidden(&[ItemRef::Movie(ids[2])], true).unwrap();

    let rows = store.movies_with_videos().unwrap();
    assert_eq!(shown(&rows), [("Salt Road (1998)".to_owned(), 2)]);
    assert_eq!((rows[0].item, rows[0].library_id), (ItemRef::Movie(ids[0]), library.id));
    assert_eq!(store.duplicate_movies().unwrap(), [[ids[3], ids[4]]]);
    assert_eq!(store.episodes_with_videos().unwrap(), []);
}

#[test]
fn episodes_that_share_all_videos_are_one_row() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Series", LibraryKind::Tv);
    let mut dvd = show(&library, "Tidewatch", vec![]);
    dvd.order = EpisodeOrder::Dvd;
    let shows = store.save_shows(&[dvd, show(&library, "Hidden", vec![])]).unwrap();
    let both = ["t/S01E01-E02.mkv", "t/S01E01-E02 720p.mkv"];
    let mut last = episode(shows[0], 1, 3, videos(&library, &["t/S01E03.mkv", "t/S01E03 720p.mkv"]));
    last.numbers.dvd = Some(EpisodeNumber { season: 1, episode: 9 });
    let episodes = [
        last,
        episode(shows[0], 1, 1, videos(&library, &both)),
        episode(shows[0], 1, 2, videos(&library, &both)),
        episode(shows[0], 1, 4, videos(&library, &["t/S01E04.mkv"])),
        // One of its two videos is that of the next one, too.
        episode(shows[0], 1, 5, videos(&library, &["t/S01E05-E06.mkv", "t/S01E05.mkv"])),
        episode(shows[0], 1, 6, videos(&library, &["t/S01E05-E06.mkv"])),
        episode(shows[1], 1, 1, videos(&library, &["h/a.mkv", "h/b.mkv"])),
    ];
    let ids = store.save_episodes(&episodes).unwrap();
    store.set_hidden(&[ItemRef::Show(shows[1])], true).unwrap();

    let rows = store.episodes_with_videos().unwrap();
    let expected = ["Tidewatch S01E01, S01E02", "Tidewatch S01E05", "Tidewatch S01E09"];
    assert_eq!(shown(&rows), expected.map(|name| (name.to_owned(), 2)));
    assert_eq!((rows[0].item, rows[0].page), (ItemRef::Episode(ids[1]), ItemRef::Show(shows[0])));
}
