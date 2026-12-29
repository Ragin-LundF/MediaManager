//! The time limits of the requirements. Run: `cargo test --release -p mm-store --test performance -- --nocapture`

#![allow(clippy::unwrap_used, reason = "test helpers may panic too")]

mod common;

use std::time::{Duration, Instant};

use common::{Fixture, artwork, episode, file, fixture, id, info, movie, person, rating, saved_library, show};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::MovieSetId;
use mm_domain::library::{Library, LibraryKind};
use mm_domain::locks::LockedFields;
use mm_domain::metadata::{Person, PersonRole, Provider};
use mm_domain::movies::{Movie, MovieSet, SetMovie};
use mm_domain::streams::HdrFormat;
use mm_store::Store;

const LIMIT: Duration = Duration::from_millis(300);

fn timed<T>(label: &str, work: impl FnOnce() -> T) -> (T, Duration) {
    let start = Instant::now();
    let result = work();
    let elapsed = start.elapsed();
    println!("{label}: {elapsed:.1?}");
    (result, elapsed)
}

/// A new store on the same file, so no connection has anything cached.
fn reopened(fixture: &Fixture) -> Store {
    Store::open(&fixture.folder.path().join("library.db")).unwrap()
}

fn cast(size: usize) -> Vec<Person> {
    (0..size).map(|number| person(&format!("Invented Actor {number}"), PersonRole::Actor)).collect()
}

fn files(library: &Library, name: &str) -> Vec<MediaFile> {
    let mut video = file(library, &format!("{name}.mkv"), FileRole::Video);
    video.info = Some(info(3840, 2160, &[HdrFormat::Hdr10], &["de", "en", "fr"]));
    vec![
        video,
        file(library, &format!("{name}.nfo"), FileRole::Nfo),
        artwork(library, &format!("{name}-poster.jpg"), ArtworkKind::Poster),
        artwork(library, &format!("{name}-fanart.jpg"), ArtworkKind::Fanart),
        artwork(library, &format!("{name}-thumb.jpg"), ArtworkKind::Thumb),
    ]
}

fn large_movie(library: &Library, number: u32) -> Movie {
    let mut movie = movie(library, &format!("Movie {number}"), files(library, &format!("Movie {number}/movie")));
    movie.metadata.plot = Some("A long and winding story. ".repeat(30));
    movie.metadata.genres = vec!["Drama".to_owned(), "Comedy".to_owned()];
    movie.metadata.cast = cast(40);
    movie.metadata.ids = vec![id(Provider::Tmdb, &number.to_string())];
    movie.metadata.ratings = vec![rating(7.4, 10.0)];
    movie
}

fn set(name: &str) -> MovieSet {
    MovieSet {
        id: MovieSetId::NEW,
        name: name.to_owned(),
        sort_name: None,
        plot: None,
        ids: vec![id(Provider::Tmdb, "9")],
        locked: LockedFields::default(),
        movies: vec![],
        files: vec![],
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "measures the release build")]
fn five_thousand_movies() {
    let fixture = fixture();
    let library = saved_library(&fixture.store, "Movies", LibraryKind::Movies);
    let movies: Vec<Movie> = (0..5000).map(|number| large_movie(&library, number)).collect();
    let (ids, _) = timed("save 5,000 movies", || fixture.store.save_movies(&movies).unwrap());

    let store = reopened(&fixture);
    let (rows, elapsed) = timed("list 5,000 movies", || store.movie_rows(Some(library.id)).unwrap());
    assert_eq!(rows.len(), 5000);
    assert!(elapsed < LIMIT, "{elapsed:?}");
    let (suspects, elapsed) = timed("damaged movies", || store.suspicious_movies(None, None).unwrap());
    assert!(suspects.is_empty() && elapsed < LIMIT, "{elapsed:?}");
    let (stored, elapsed) = timed("sizes of a library", || store.stored_files().unwrap());
    assert!(stored.iter().map(|stored| stored.files).sum::<usize>() == 5000 && elapsed < LIMIT, "{elapsed:?}");
    let (missing, elapsed) = timed("missing languages", || store.movies_without_languages(Some(library.id)).unwrap());
    assert!(missing.values().all(|missing| missing.audio.len() == 23 && missing.subtitles.len() == 26));
    assert!(missing.len() == 5000 && elapsed < LIMIT, "{elapsed:?}");
    timed("search texts", || store.movie_search_texts().unwrap());
    timed("known files (25,000)", || store.known_files(library.id).unwrap());
    let listed: Vec<SetMovie> = (0..10)
        .map(|number| SetMovie {
            id: id(Provider::Tmdb, &number.to_string()),
            title: "Listed".into(),
            release_date: None,
        })
        .collect();
    let sets: Vec<MovieSet> = (0..500).map(|number| set(&format!("Set {number}"))).collect();
    for set in store.save_movie_sets(&sets).unwrap() {
        store.save_set_list(set, &id(Provider::Tmdb, "9"), &listed).unwrap();
    }
    let (lists, elapsed) = timed("lists of 500 sets", || store.set_lists().unwrap());
    assert!(lists.len() == 500 && elapsed < LIMIT, "{elapsed:?}");
    let (duplicates, elapsed) = timed("duplicates", || store.duplicate_movies().unwrap());
    assert!(duplicates.is_empty() && elapsed < LIMIT, "{elapsed:?}");
    let mut twice = movies;
    for (number, (movie, id)) in twice.iter_mut().zip(&ids).enumerate() {
        movie.id = *id;
        movie.files.extend(files(&library, &format!("Movie {number}/720p")).into_iter().take(1));
    }
    store.save_movies(&twice).unwrap();
    let store = reopened(&fixture);
    let (copies, elapsed) = timed("5,000 movies with versions", || store.movies_with_videos().unwrap());
    assert!(copies.len() == 5000 && elapsed < LIMIT, "{elapsed:?}");
    timed("one movie", || store.movie(ids[2500]).unwrap());
}

#[test]
#[cfg_attr(debug_assertions, ignore = "measures the release build")]
fn four_hundred_shows_with_twenty_thousand_episodes() {
    let fixture = fixture();
    let library = saved_library(&fixture.store, "Series", LibraryKind::Tv);
    let shows: Vec<_> = (0..400)
        .map(|number| {
            let mut show = show(&library, &format!("Show {number}"), files(&library, &format!("Show {number}/show")));
            show.metadata.cast = cast(40);
            show
        })
        .collect();
    let ids = fixture.store.save_shows(&shows).unwrap();
    timed("save 20,000 episodes", || {
        for (index, show_id) in ids.iter().enumerate() {
            let episodes: Vec<_> = (0..50)
                .map(|number| {
                    let name = format!("Show {index}/S{}E{}", number / 10, number % 10);
                    let mut episode = episode(*show_id, number / 10, number % 10, files(&library, &name));
                    episode.metadata.plot = Some("Something happens. ".repeat(20));
                    episode.metadata.cast = cast(5);
                    episode
                })
                .collect();
            fixture.store.save_episodes(&episodes).unwrap();
        }
    });

    let store = reopened(&fixture);
    let (rows, elapsed) = timed("list 400 shows", || store.show_rows(Some(library.id)).unwrap());
    assert!(rows.len() == 400 && rows.iter().all(|row| row.episode_count == 50 && row.season_count == 4));
    assert!(elapsed < LIMIT, "{elapsed:?}");
    let (suspects, elapsed) = timed("damaged episodes", || store.suspicious_episodes(None, None).unwrap());
    assert!(suspects.is_empty() && elapsed < LIMIT, "{elapsed:?}");
    let (copies, elapsed) = timed("episodes with versions, none", || store.episodes_with_videos().unwrap());
    assert!(copies.is_empty() && elapsed < LIMIT, "{elapsed:?}");
    timed("list 50 episodes", || store.episode_rows(ids[200]).unwrap());
    timed("50 episodes with details", || store.episodes(ids[200]).unwrap());

    // The most there can be: every episode is there twice.
    for (index, show_id) in ids.iter().enumerate() {
        let mut episodes = store.episodes(*show_id).unwrap();
        for (number, episode) in episodes.iter_mut().enumerate() {
            episode.files.extend(files(&library, &format!("Show {index}/{number} 720p")).into_iter().take(1));
        }
        store.save_episodes(&episodes).unwrap();
    }
    let store = reopened(&fixture);
    let (copies, elapsed) = timed("20,000 episodes with versions", || store.episodes_with_videos().unwrap());
    assert!(copies.len() == 20_000 && elapsed < Duration::from_secs(1), "{elapsed:?}");
}
