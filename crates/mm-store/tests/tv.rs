#![allow(clippy::unwrap_used, reason = "test helpers may panic too")]

mod common;

use common::{Fixture, artwork, episode, file, fixture, id, info, person, saved_library, show};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::FileRole;
use mm_domain::ids::{ItemRef, SeasonId, ShowId};
use mm_domain::library::{Library, LibraryKind};
use mm_domain::locks::LockedFields;
use mm_domain::metadata::{PersonRole, Provider};
use mm_domain::release::{MediaSource, Resolution};
use mm_domain::rows::AttentionFlag as Flag;
use mm_domain::tv::{
    AlternativeOrder, EpisodeNumber, EpisodeNumbers, EpisodeOrder, OrderKind, Season, SeasonMetadata, ShowStatus,
};
use time::macros::date;

fn with_show() -> (Fixture, Library, ShowId) {
    let fixture = fixture();
    let library = saved_library(&fixture.store, "Series", LibraryKind::Tv);
    let mut item = show(&library, "Tidewatch", vec![artwork(&library, "Tidewatch/poster.jpg", ArtworkKind::Poster)]);
    item.metadata.status = Some(ShowStatus::Ended);
    item.metadata.crew = vec![person("Mara Quill", PersonRole::Creator)];
    let id = fixture.store.save_shows(&[item]).unwrap()[0];
    (fixture, library, id)
}

#[test]
fn a_show_with_seasons_and_episodes_is_read_back_as_it_was_saved() {
    let (fixture, library, show_id) = with_show();
    let store = &fixture.store;
    let mut show = store.show(show_id).unwrap().unwrap();
    show.order = EpisodeOrder::Alternative;
    let name = "Story".to_owned();
    show.alternative =
        Some(AlternativeOrder { provider: Provider::Tmdb, id: "g1".to_owned(), name, kind: OrderKind::StoryArc });
    show.user_rating = Some(9.5);
    show.note = Some("Rewatch".to_owned());
    store.save_shows(&[show.clone()]).unwrap();
    assert_eq!(store.show(show_id).unwrap().unwrap(), show);
    assert_eq!(store.show_search_texts().unwrap(), [(show_id, "tidewatch\nmara quill".to_owned())]);

    let mut season = Season {
        id: SeasonId::NEW,
        show_id,
        number: 1,
        metadata: SeasonMetadata { title: "The Storm".to_owned(), ..Default::default() },
        locked: LockedFields::default(),
        files: vec![artwork(&library, "Tidewatch/season01-poster.jpg", ArtworkKind::Poster)],
    };
    season.id = store.save_seasons(&[season.clone()]).unwrap()[0];
    let stored = store.seasons(show_id).unwrap();
    season.files[0].id = stored[0].files[0].id;
    assert_eq!(stored, [season]);

    let mut first = episode(show_id, 1, 1, vec![file(&library, "Tidewatch/S01E01.mkv", FileRole::Video)]);
    first.metadata.first_aired = Some(date!(2010 - 02 - 03));
    first.source = Some(MediaSource::WebDl);
    first.id = store.save_episodes(&[first.clone()]).unwrap()[0];
    let stored = store.episode(first.id).unwrap().unwrap();
    first.files[0].id = stored.files[0].id;
    assert_eq!(stored, first);
    assert_eq!(store.episodes(show_id).unwrap(), [first]);
}

#[test]
fn a_file_with_two_episodes_goes_with_the_last_of_them() {
    let (fixture, library, show_id) = with_show();
    let store = &fixture.store;
    let shared = || vec![file(&library, "Tidewatch/S01E01-E02.mkv", FileRole::Video)];
    let ids = store.save_episodes(&[episode(show_id, 1, 1, shared()), episode(show_id, 1, 2, shared())]).unwrap();
    let videos = || {
        let mut files = store.known_files(library.id).unwrap();
        files.retain(|file| file.path.ends_with("S01E01-E02.mkv"));
        files
    };
    assert_eq!(videos()[0].owners, ids.iter().map(|id| ItemRef::Episode(*id)).collect::<Vec<_>>());

    store.remove_items(&[ItemRef::Episode(ids[0])]).unwrap();
    assert_eq!(videos()[0].owners, [ItemRef::Episode(ids[1])]);
    let mut second = store.episode(ids[1]).unwrap().unwrap();
    second.files.clear();
    store.save_episodes(&[second]).unwrap();
    assert_eq!(videos().len(), 0);

    store.save_episodes(&[episode(show_id, 1, 3, shared())]).unwrap();
    store.remove_items(&[ItemRef::Show(show_id)]).unwrap();
    assert_eq!(store.known_files(library.id).unwrap().len(), 0);
}

#[test]
fn a_show_row_counts_what_is_there_and_what_is_missing() {
    let (fixture, library, show_id) = with_show();
    let store = &fixture.store;
    let video = |name: &str| vec![file(&library, name, FileRole::Video)];
    let mut watched = episode(show_id, 1, 1, video("Tidewatch/1x01.mkv"));
    watched.files[0].info = Some(info(1920, 800, &[], &[]));
    watched.user.watched = true;
    let mut special = episode(show_id, 0, 1, video("Tidewatch/0x01.mkv"));
    special.files[0].info = Some(info(720, 576, &[], &[]));
    let mut unnumbered = episode(show_id, 1, 1, video("Tidewatch/unknown.mkv"));
    unnumbered.numbers = EpisodeNumbers::default();
    let mut aired = episode(show_id, 2, 1, vec![]);
    aired.metadata.first_aired = Some(date!(2010 - 01 - 01));
    let mut future = episode(show_id, 2, 2, vec![]);
    future.metadata.first_aired = Some(date!(9000 - 01 - 01));
    let mut missing_special = episode(show_id, 0, 2, vec![]);
    missing_special.metadata.first_aired = Some(date!(2010 - 01 - 01));
    store.save_episodes(&[watched, special, unnumbered, aired, future, missing_special]).unwrap();

    let row = store.show_rows(Some(library.id)).unwrap().remove(0);
    assert_eq!((row.season_count, row.episode_count, row.watched_count, row.missing_count), (1, 3, 1, 1));
    assert_eq!((row.home.root, row.home.folder), (library.roots[0].id, "Tidewatch".into()));
    assert_eq!(row.status, Some(ShowStatus::Ended));
    assert_eq!(row.resolutions, [Resolution::P576, Resolution::P1080]);
    assert!(row.poster.is_some());
    assert_eq!(
        row.attention,
        [Flag::Unidentified, Flag::MissingNfo, Flag::MissingFanart, Flag::MissingEpisodes, Flag::MissingNumber]
    );

    let mut videos = store.known_files(library.id).unwrap();
    videos.retain(|file| file.path.extension().is_some_and(|extension| extension == "mkv"));
    let videos: Vec<_> = videos.iter().map(|file| file.id).collect();
    let is_gone = || store.show_rows(None).unwrap().remove(0).gone;
    store.set_files_missing(&videos[1..], true).unwrap();
    assert!(!is_gone(), "one episode is left");
    store.set_files_missing(&videos, true).unwrap();
    assert!(is_gone());
}

#[test]
fn what_the_user_does_not_want_needs_no_attention_and_stays_so_when_it_is_saved_again() {
    let (fixture, library, show_id) = with_show();
    let store = &fixture.store;
    let mut hole = episode(show_id, 1, 1, vec![]);
    hole.metadata.first_aired = Some(date!(2010 - 01 - 01));
    let hole = store.save_episodes(&[hole]).unwrap()[0];
    let row = || store.show_rows(Some(library.id)).unwrap().remove(0);
    assert_eq!((row().missing_count, row().gone), (1, false), "it never had a video");

    store.set_episodes_not_collecting(&[hole], true).unwrap();
    store.save_episodes(&store.episodes(show_id).unwrap()).unwrap();
    assert_eq!(row().missing_count, 0);
    assert!(!row().attention.contains(&Flag::MissingEpisodes));
    assert!(store.episode_rows(show_id).unwrap()[0].not_collecting);

    store.set_hidden(&[ItemRef::Show(show_id)], true).unwrap();
    store.save_shows(&[store.show(show_id).unwrap().unwrap()]).unwrap();
    assert_eq!((row().hidden, row().attention.len()), (true, 0));
    store.set_hidden(&[ItemRef::Show(show_id)], false).unwrap();
    assert!(!row().hidden && !row().attention.is_empty());
}

#[test]
fn episode_rows_use_the_order_of_the_show() {
    let (fixture, library, show_id) = with_show();
    let store = &fixture.store;
    let mut video = file(&library, "Tidewatch/1x02.mkv", FileRole::Video);
    video.info = Some(info(1280, 720, &[], &["en"]));
    let mut second = episode(show_id, 1, 2, vec![video, artwork(&library, "Tidewatch/1x02.jpg", ArtworkKind::Thumb)]);
    second.numbers.dvd = Some(EpisodeNumber { season: 1, episode: 1 });
    second.metadata.ids = vec![id(Provider::Tvdb, "5")];
    second.metadata.first_aired = Some(date!(2010 - 01 - 08));
    let mut first = episode(show_id, 1, 1, vec![]);
    first.numbers.dvd = Some(EpisodeNumber { season: 1, episode: 2 });
    let ids = store.save_episodes(&[first, second]).unwrap();

    let order = || store.episode_rows(show_id).unwrap().iter().map(|row| row.id).collect::<Vec<_>>();
    assert_eq!(order(), ids);
    let mut show = store.show(show_id).unwrap().unwrap();
    show.order = EpisodeOrder::Dvd;
    store.save_shows(&[show]).unwrap();
    assert_eq!(order(), [ids[1], ids[0]]);

    let rows = store.episode_rows(show_id).unwrap();
    assert_eq!((rows[0].resolution, rows[0].first_aired), (Some(Resolution::P720), Some(date!(2010 - 01 - 08))));
    assert!(rows[0].has_video() && rows[0].thumb.is_some());
    assert_eq!(rows[0].attention, [Flag::MissingNfo]);
    assert_eq!((rows[1].has_video(), rows[1].attention.len()), (false, 0));
    let videos = store.known_files(library.id).unwrap().into_iter().find(|file| file.path.ends_with("1x02.mkv"));
    assert_eq!((rows[0].video, rows[1].video), (videos.map(|file| file.id), None));
}
