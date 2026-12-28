//! Scans of TV libraries.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::fs;

use common::{Fixture, fixture, wait};
use mm_app::ShowDetail;
use mm_domain::ids::{LibraryId, ShowId};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockableField;
use mm_domain::tv::EpisodeNumber;

fn scanned(files: &[(&str, &str)]) -> (Fixture, LibraryId) {
    let fixture = fixture();
    for (path, content) in files {
        fixture.write(&format!("Series/{path}"), content);
    }
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    (fixture, library)
}

fn only_show(fixture: &Fixture, library: LibraryId) -> ShowDetail {
    let rows = wait(fixture.app.shows(Some(library))).unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    wait(fixture.app.show(rows[0].id)).unwrap().unwrap()
}

/// Season, episode and title.
fn episodes(fixture: &Fixture, show: ShowId) -> Vec<(u32, u32, String)> {
    let rows = wait(fixture.app.episodes(show)).unwrap().into_iter();
    rows.map(|row| {
        let number = row.number.unwrap_or(EpisodeNumber { season: 99, episode: 99 });
        (number.season, number.episode, row.title)
    })
    .collect()
}

fn block(season: u32, episode: u32, title: &str) -> String {
    format!(
        "<episodedetails><title>{title}</title><season>{season}</season><episode>{episode}</episode></episodedetails>"
    )
}

#[test]
fn a_show_comes_with_seasons_episodes_and_their_nfos() {
    let two = format!("{}\n{}", block(1, 1, "Secrets"), block(1, 2, "Lies"));
    let (fixture, library) = scanned(&[
        (
            "Dark (2017)/tvshow.nfo",
            "<tvshow><title>Dark!</title><namedseason number=\"1\">Cycle one</namedseason></tvshow>",
        ),
        ("Dark (2017)/season02-poster.jpg", "image"),
        ("Dark (2017)/Season 1/Dark.S01E01-E02.mkv", "a"),
        ("Dark (2017)/Season 1/Dark.S01E01-E02.nfo", &two),
        ("Dark (2017)/Season 1/Dark.S01E03.Past.and.Present.mkv", "bb"),
        ("Dark (2017)/Season 1/making of.mkv", "ccc"),
        ("lonely.mkv", "x"),
    ]);
    let ShowDetail { show, seasons } = only_show(&fixture, library);
    assert_eq!((show.metadata.title.as_str(), show.metadata.year), ("Dark!", Some(2017)));
    let seasons: Vec<_> =
        seasons.iter().map(|season| (season.number, season.metadata.title.as_str(), season.files.len())).collect();
    assert_eq!(seasons, [(1, "Cycle one", 0), (2, "", 1)]);
    let expected = [(1, 1, "Secrets"), (1, 2, "Lies"), (1, 3, "Past and Present"), (99, 99, "making of")];
    assert_eq!(
        episodes(&fixture, show.id),
        expected.map(|(season, episode, title)| (season, episode, title.to_owned()))
    );

    let rows = wait(fixture.app.episodes(show.id)).unwrap();
    let files = |index: usize| wait(fixture.app.episode(rows[index].id)).unwrap().unwrap().files;
    assert!(files(0).len() == 2 && files(0) == files(1));
    let unassigned = wait(fixture.app.unassigned_videos(library)).unwrap();
    assert!(unassigned.len() == 1 && unassigned[0].ends_with("Series/lonely.mkv"));
}

#[test]
fn a_rescan_keeps_edited_episodes_also_when_files_are_renamed() {
    let (fixture, library) = scanned(&[
        ("Dark/Dark.S01E01.mkv", "first"),
        ("Dark/Dark.S01E01.nfo", &block(1, 1, "Secrets")),
        ("Dark/Dark.S01E02.mkv", "second one"),
    ]);
    let show = only_show(&fixture, library).show.id;
    let store = fixture.store();
    let mut stored = store.episodes(show).unwrap();
    for episode in &mut stored {
        episode.metadata.title = format!("Mine {}", episode.id.0);
        episode.locked.fields.insert(LockableField::Title);
        episode.user.watched = true;
    }
    store.save_episodes(&stored).unwrap();

    fs::rename(fixture.path("Series/Dark/Dark.S01E02.mkv"), fixture.path("Series/Dark/Dark - 1x02.mkv")).unwrap();
    fixture.write("Series/Dark/Dark.S01E01.nfo", &block(1, 1, "Changed outside"));
    fixture.write("Series/Dark/Dark.S01E03.mkv", "the third one");
    fs::rename(fixture.path("Series/Dark"), fixture.path("Series/Dark (2017)")).unwrap();
    fixture.scan(library);

    assert_eq!(only_show(&fixture, library).show.id, show);
    let after = store.episodes(show).unwrap();
    assert_eq!(after.len(), 3);
    for (after, before) in after.iter().zip(&stored) {
        assert_eq!((after.id, &after.metadata, &after.user), (before.id, &before.metadata, &before.user));
        assert!(after.files.iter().all(|file| !file.missing), "{:?}", after.files);
    }
}

#[test]
fn a_new_video_fills_an_episode_that_was_missing() {
    let (fixture, library) = scanned(&[("Dark/Dark.S01E01.mkv", "first"), ("Dark/Dark.S01E02.mkv", "second one")]);
    let show = only_show(&fixture, library).show.id;
    let before = wait(fixture.app.episodes(show)).unwrap();
    fs::remove_file(fixture.path("Series/Dark/Dark.S01E02.mkv")).unwrap();
    fixture.scan(library);
    assert_eq!(wait(fixture.app.episodes(show)).unwrap().iter().filter(|row| row.has_video()).count(), 1);

    fixture.write("Series/Dark/Dark S01E02 better.mkv", "another copy of it");
    fixture.scan(library);
    let after = wait(fixture.app.episodes(show)).unwrap();
    assert_eq!(
        after.iter().map(|row| (row.id, row.has_video())).collect::<Vec<_>>(),
        [(before[0].id, true), (before[1].id, true)]
    );
}

#[test]
fn two_episodes_with_the_same_number_stay_two() {
    let (fixture, library) = scanned(&[("Dark/S01E01 Secrets.mkv", "a"), ("Dark/S01E01 Lies.mkv", "bb")]);
    let show = only_show(&fixture, library).show.id;
    let before = wait(fixture.app.episodes(show)).unwrap();
    assert_eq!(before.len(), 2);
    fixture.write("Series/Dark/poster.jpg", "image");
    fixture.scan(library);
    assert_eq!(wait(fixture.app.episodes(show)).unwrap(), before);
}

#[test]
fn an_episode_moved_to_another_show_keeps_its_data() {
    let (fixture, library) = scanned(&[("Dark/Dark.S01E01.mkv", "first"), ("Dark/Dark.S01E02.mkv", "second one")]);
    let show = only_show(&fixture, library).show.id;
    let store = fixture.store();
    let mut moved = store.episodes(show).unwrap().pop().unwrap();
    moved.user.watched = true;
    store.save_episodes(std::slice::from_ref(&moved)).unwrap();

    fs::create_dir(fixture.path("Series/Lost")).unwrap();
    fs::rename(fixture.path("Series/Dark/Dark.S01E02.mkv"), fixture.path("Series/Lost/Lost.S01E02.mkv")).unwrap();
    fixture.scan(library);
    let after = store.episode(moved.id).unwrap().unwrap();
    assert!(after.show_id != show && after.user.watched);
    assert_eq!(store.episodes(show).unwrap().len(), 1);
}

#[test]
fn a_video_without_a_show_is_remembered_until_it_has_one() {
    let (fixture, library) = scanned(&[("Dark.S01E01.mkv", "first")]);
    assert_eq!(wait(fixture.app.shows(Some(library))).unwrap(), []);
    let unassigned = |fixture: &Fixture| wait(fixture.app.unassigned_videos(library)).unwrap();
    let fixture = fixture.reopen();
    let videos = unassigned(&fixture);
    assert!(videos.len() == 1 && videos[0].ends_with("Series/Dark.S01E01.mkv"), "{videos:?}");

    fs::create_dir(fixture.path("Series/Dark")).unwrap();
    fs::rename(fixture.path("Series/Dark.S01E01.mkv"), fixture.path("Series/Dark/Dark.S01E01.mkv")).unwrap();
    fixture.scan(library);
    assert_eq!(unassigned(&fixture).len(), 0);
    assert_eq!(wait(fixture.app.shows(Some(library))).unwrap().len(), 1);
}
