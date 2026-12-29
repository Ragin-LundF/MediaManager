//! Videos that may be damaged.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::{episode, file, fixture, info, movie, saved_library, show};
use mm_domain::files::{FileProblem, FileRole, MediaFile};
use mm_domain::ids::{MediaFileId, Timestamp};
use mm_domain::library::{Library, LibraryKind};
use mm_domain::release::Edition;
use mm_domain::streams::MediaInfo;
use mm_domain::tv::Episode;
use mm_store::{Runtime, Store};

fn video(library: &Library, path: &str, minutes: u32) -> MediaFile {
    let info = MediaInfo { duration_secs: Some(minutes * 60), ..info(1920, 1080, &[], &[]) };
    MediaFile { info: Some(info), ..file(library, path, FileRole::Video) }
}

fn stored(store: &Store) -> Vec<Option<FileProblem>> {
    store.suspicious_movies(None, None).unwrap().into_iter().map(|suspect| suspect.stored).collect()
}

#[test]
fn a_problem_stays_until_the_file_changes_or_can_be_read() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Movies", LibraryKind::Movies);
    let id = store.save_movies(&[movie(&library, "Heat", vec![file(&library, "a.mkv", FileRole::Video)])]).unwrap()[0];
    let mut heat = store.movie(id).unwrap().unwrap();
    let video = heat.files[0].id;
    let content = (1000, Timestamp(1_700_000_000));

    // Not for a file that is another one by now.
    assert!(!store.set_video_problem(video, (1001, content.1), Some(FileProblem::Unreadable)).unwrap());
    assert!(!store.set_video_problem(video, (1000, Timestamp(5)), Some(FileProblem::Unreadable)).unwrap());
    assert_eq!(stored(store), []);

    assert!(store.set_video_problem(video, content, Some(FileProblem::Unreadable)).unwrap());
    assert!(!store.set_video_problem(video, content, None).unwrap());
    // A rename and an edit change nothing in the file.
    heat.files[0].path = "b.mkv".into();
    store.save_movies(std::slice::from_ref(&heat)).unwrap();
    assert_eq!(stored(store), [Some(FileProblem::Unreadable)]);
    store.save_media_infos(&[(video, info(1920, 1080, &[], &[]))]).unwrap();
    assert_eq!(stored(store), []);

    // A missing end outlives all that ffprobe says.
    assert!(store.set_video_problem(video, content, Some(FileProblem::Unreadable)).unwrap());
    assert!(store.set_video_problem(video, content, Some(FileProblem::EndsEarly)).unwrap());
    assert!(!store.set_video_problem(video, content, Some(FileProblem::Unreadable)).unwrap());
    store.save_media_infos(&[(video, info(1920, 1080, &[], &[]))]).unwrap();
    assert_eq!(stored(store), [Some(FileProblem::EndsEarly)]);
    assert!(store.set_video_problem(video, content, None).unwrap());

    for (size, modified) in [(1001, content.1), (1001, Timestamp(6))] {
        let now = &store.movie(id).unwrap().unwrap().files[0];
        store.set_video_problem(video, (now.size, now.modified), Some(FileProblem::EndsEarly)).unwrap();
        assert_eq!(stored(store), [Some(FileProblem::EndsEarly)]);
        (heat.files[0].size, heat.files[0].modified) = (size, modified);
        store.save_movies(std::slice::from_ref(&heat)).unwrap();
        assert_eq!(stored(store), [], "a changed file is a new one");
    }
    let now = (1001, Timestamp(6));
    store.set_video_problem(video, now, Some(FileProblem::EndsEarly)).unwrap();
    assert!(store.set_video_problem(video, now, None).unwrap());
    assert_eq!(stored(store), []);
}

#[test]
fn a_movie_is_short_only_when_its_runtime_is_that_of_the_file() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Movies", LibraryKind::Movies);
    let short = |title: &str, runtime: Option<u32>, minutes: u32, change: &dyn Fn(&mut mm_domain::movies::Movie)| {
        let mut movie = movie(&library, title, vec![video(&library, &format!("{title}/a.mkv"), minutes)]);
        movie.metadata.runtime_minutes = runtime;
        change(&mut movie);
        let id = store.save_movies(&[movie]).unwrap()[0];
        store.suspicious_movies(None, Some(id)).unwrap().iter().any(|suspect| suspect.runtime == Runtime::Short)
    };
    assert!(short("Cut", Some(170), 101, &|_| {}));
    assert!(!short("Limit", Some(170), 102, &|_| {}));
    assert!(!short("Never matched", None, 1, &|_| {}));
    assert!(!short("A film of minutes", Some(5), 2, &|_| {}));
    assert!(!short("Other cut", Some(170), 90, &|movie| movie.edition = Some(Edition::Extended)));
    assert!(!short("In parts", Some(170), 85, &|movie| movie.files[0].part = Some(1)));
    assert!(!short("Gone", Some(170), 20, &|movie| movie.files[0].missing = true));
    assert!(!short("Extra", Some(170), 20, &|movie| movie.files[0].role = FileRole::Extra));
}

/// Which files of a show are short, by their episodes: number, runtime and length.
fn short_episodes(episodes: &[(u32, u32, u32)], change: impl Fn(&mut Vec<Episode>)) -> Vec<String> {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Series", LibraryKind::Tv);
    let id = store.save_shows(&[show(&library, "Tidewatch", vec![])]).unwrap()[0];
    let mut all: Vec<Episode> = episodes
        .iter()
        .map(|(number, runtime, minutes)| {
            let mut episode = episode(id, 1, *number, vec![video(&library, &format!("{number}.mkv"), *minutes)]);
            episode.metadata.runtime_minutes = Some(*runtime);
            episode
        })
        .collect();
    change(&mut all);
    store.save_episodes(&all).unwrap();
    let suspects = store.suspicious_episodes(Some(library.id), None).unwrap();
    assert!(suspects.iter().all(|(show, _)| *show == id));
    suspects.into_iter().map(|(_, suspect)| suspect.path.display().to_string()).collect()
}

#[test]
fn an_episode_is_short_only_when_the_runtimes_are_those_of_the_episodes() {
    let own = [(1, 52, 51), (2, 47, 47), (3, 55, 20)];
    assert_eq!(short_episodes(&own, |_| {}), ["3.mkv"]);
    assert_eq!(short_episodes(&[(1, 45, 44), (2, 45, 45), (3, 45, 20)], |_| {}), [""; 0], "that of the series");
    assert_eq!(short_episodes(&[(1, 30, 11), (2, 30, 11), (3, 25, 24)], |_| {}), [""; 0], "that of the slot");
    let special = |all: &mut Vec<Episode>| all[2].numbers.aired.as_mut().unwrap().season = 0;
    assert_eq!(short_episodes(&own, special), [""; 0]);
    let part = |all: &mut Vec<Episode>| all[2].files[0].part = Some(1);
    assert_eq!(short_episodes(&own, part), [""; 0]);
    // The third episode is in the file of the second one.
    let shared = |all: &mut Vec<Episode>| {
        all[2].files = vec![all[1].files[0].clone()];
        for file in [1, 2] {
            all[file].metadata.runtime_minutes = Some(100);
        }
    };
    assert_eq!(short_episodes(&[(1, 52, 51), (2, 47, 47), (3, 55, 20), (4, 50, 50), (5, 50, 50)], shared), [""; 0]);
}

#[test]
fn what_was_found_in_a_file_counts_for_each_of_its_episodes() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Series", LibraryKind::Tv);
    let id = store.save_shows(&[show(&library, "Tidewatch", vec![])]).unwrap()[0];
    let both = || vec![file(&library, "1-2.mkv", FileRole::Video)];
    store.save_episodes(&[episode(id, 1, 1, both()), episode(id, 1, 2, both())]).unwrap();
    let video: MediaFileId = store.known_files(library.id).unwrap()[0].id;
    let content = (1000, Timestamp(1_700_000_000));
    store.set_video_problem(video, content, Some(FileProblem::EndsEarly)).unwrap();
    let suspects = store.suspicious_episodes(None, Some(id)).unwrap();
    assert_eq!(
        suspects.iter().map(|(_, suspect)| suspect.stored).collect::<Vec<_>>(),
        [Some(FileProblem::EndsEarly); 2]
    );
}
