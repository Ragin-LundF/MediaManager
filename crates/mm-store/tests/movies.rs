#![allow(clippy::unwrap_used, reason = "test helpers may panic too")]

mod common;

use std::path::PathBuf;

use common::{Fixture, artwork, file, fixture, id, info, movie, person, rating, saved_library};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, SubtitleTags};
use mm_domain::ids::{ItemRef, MovieId, MovieSetId, Timestamp};
use mm_domain::library::{Library, LibraryKind};
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::{Certification, PersonRole, Provider, UserState};
use mm_domain::movies::{Movie, MovieSet};
use mm_domain::release::{Edition, MediaSource, Resolution};
use mm_domain::rows::AttentionFlag as Flag;
use mm_domain::streams::HdrFormat;
use mm_store::{Error, Store};
use time::macros::date;

fn with_library() -> (Fixture, Library) {
    let fixture = fixture();
    let library = saved_library(&fixture.store, "Movies", LibraryKind::Movies);
    (fixture, library)
}

/// A movie with two versions and every kind of data.
fn full_movie(library: &Library) -> Movie {
    let mut uhd = file(library, "Glass Harbor/uhd.mkv", FileRole::Video);
    uhd.info = Some(info(3840, 1600, &[HdrFormat::DolbyVision, HdrFormat::Hdr10], &["de", "en"]));
    uhd.version = Some("2160p".to_owned());
    let mut hd = file(library, "Glass Harbor/hd.mkv", FileRole::Video);
    hd.info = Some(info(1920, 800, &[], &["en", "fr"]));
    let subtitle = SubtitleTags { language: Some("de".to_owned()), forced: true, sdh: false };
    let files = vec![
        artwork(library, "Glass Harbor/fanart.jpg", ArtworkKind::Fanart),
        hd,
        file(library, "Glass Harbor/movie.nfo", FileRole::Nfo),
        artwork(library, "Glass Harbor/poster.jpg", ArtworkKind::Poster),
        file(library, "Glass Harbor/uhd.de.forced.srt", FileRole::Subtitle(subtitle)),
        uhd,
    ];
    let mut movie = movie(library, "Glass Harbor", files);
    movie.metadata.original_title = Some("Der GLÄSERNE Hafen".to_owned());
    movie.metadata.year = Some(2011);
    movie.metadata.release_date = Some(date!(2011 - 03 - 04));
    movie.metadata.genres = vec!["Drama".to_owned()];
    movie.metadata.tags = vec!["sea".to_owned()];
    movie.metadata.certification = Some(Certification { country: Some("DE".to_owned()), value: "FSK 12".to_owned() });
    movie.metadata.ratings = vec![rating(78.0, 100.0)];
    movie.metadata.ids = vec![id(Provider::Tmdb, "4711")];
    movie.metadata.cast = vec![person("Ida Nordlund", PersonRole::Actor)];
    movie.metadata.crew = vec![person("Ole Brandt", PersonRole::Director), person("Una Writer", PersonRole::Writer)];
    movie.locked = LockedFields { all: false, fields: [LockableField::Title].into() };
    movie.user = UserState {
        watched: true,
        play_count: 3,
        last_played: Some(Timestamp(1_750_000_000)),
        rating: Some(8.7),
        note: Some("Again!".to_owned()),
    };
    movie.edition = Some(Edition::DirectorsCut);
    movie.source = Some(MediaSource::UhdBluray);
    movie.original_filename = Some("glass.harbor.mkv".to_owned());
    movie
}

fn save(store: &Store, movie: &Movie) -> Movie {
    let id = store.save_movies(std::slice::from_ref(movie)).unwrap()[0];
    store.movie(id).unwrap().unwrap()
}

#[test]
fn a_movie_is_read_back_as_it_was_saved() {
    let (fixture, library) = with_library();
    let mut expected = full_movie(&library);
    let saved = save(&fixture.store, &expected);
    expected.id = saved.id;
    for (file, stored) in expected.files.iter_mut().zip(&saved.files) {
        file.id = stored.id;
    }
    assert_eq!(saved, expected);
    assert_eq!(save(&fixture.store, &saved), saved, "saving again changes nothing");
}

#[test]
fn a_row_sums_up_the_movie_and_its_versions() {
    let (fixture, library) = with_library();
    let saved = save(&fixture.store, &full_movie(&library));
    let row = fixture.store.movie_rows(Some(library.id)).unwrap().remove(0);

    assert_eq!(row.id, saved.id);
    assert_eq!((row.title.as_str(), row.year, row.rating), ("Glass Harbor", Some(2011), Some(7.8)));
    assert_eq!((row.genres, row.tags), (saved.metadata.genres, saved.metadata.tags));
    assert_eq!((row.certification.as_deref(), row.edition, row.source), (Some("FSK 12"), saved.edition, saved.source));
    assert_eq!((row.resolution, row.size), (Some(Resolution::P2160), 2000));
    assert_eq!(row.hdr, [HdrFormat::DolbyVision, HdrFormat::Hdr10]);
    assert_eq!(row.video_codec.as_deref(), Some("hevc"));
    assert_eq!(row.audio_languages, ["en", "fr", "de"]);
    assert_eq!(row.poster.unwrap().file_id, saved.files[3].id);
    assert!(row.watched);
    assert_eq!(row.attention, []);
}

#[test]
fn attention_follows_the_files_on_disk() {
    let (fixture, library) = with_library();
    let store = &fixture.store;
    let flags = || store.movie_rows(None).unwrap().remove(0).attention;
    let bare = save(store, &movie(&library, "Bare", vec![file(&library, "Bare/bare.mkv", FileRole::Video)]));
    let expected = [Flag::Unidentified, Flag::MissingNfo, Flag::MissingPoster, Flag::MissingFanart];
    assert_eq!(flags(), expected);

    store.set_movies_need_review(&[bare.id], true).unwrap();
    assert!(flags().contains(&Flag::NeedsReview));

    store.set_files_missing(&[bare.files[0].id], true).unwrap();
    assert!(flags().contains(&Flag::MissingVideo));
    store.set_files_missing(&[bare.files[0].id], false).unwrap();
    assert!(!flags().contains(&Flag::MissingVideo));
    store.set_root_offline(library.roots[0].id, true).unwrap();
    assert!(flags().contains(&Flag::MissingVideo));
}

#[test]
fn renamed_files_keep_their_ids_even_when_they_swap_names() {
    let (fixture, library) = with_library();
    let mut saved = save(&fixture.store, &full_movie(&library));
    let (first, second) = (saved.files[1].path.clone(), saved.files[5].path.clone());
    saved.files[1].path = second;
    saved.files[5].path = first;
    saved.files[0].path = PathBuf::from("Moved/fanart.jpg");
    let mut renamed = save(&fixture.store, &saved);

    renamed.files.sort_by_key(|file| file.id);
    saved.files.sort_by_key(|file| file.id);
    assert_eq!(renamed.files, saved.files);
}

#[test]
fn a_rescan_keeps_technical_data_of_unchanged_files_only() {
    let (fixture, library) = with_library();
    let store = &fixture.store;
    let saved = save(store, &full_movie(&library));
    let mut rescanned = saved.clone();
    rescanned.files.remove(0);
    for file in &mut rescanned.files {
        file.id = mm_domain::ids::MediaFileId::NEW;
        file.info = None;
    }
    rescanned.files[0].size += 1;
    let after = save(store, &rescanned);

    assert_eq!(after.files.len(), 5);
    assert_eq!((after.files[0].id, &after.files[0].info), (saved.files[1].id, &None));
    assert_eq!(after.files[4], saved.files[5]);
}

#[test]
fn a_file_belongs_to_the_movie_that_was_saved_last() {
    let (fixture, library) = with_library();
    let store = &fixture.store;
    let video = || vec![file(&library, "Shared/part.mkv", FileRole::Video)];
    let first = save(store, &movie(&library, "First", video()));
    let second = save(store, &movie(&library, "Second", video()));
    assert_eq!(store.movie(first.id).unwrap().unwrap().files.len(), 0);
    assert_eq!(store.known_files(library.id).unwrap()[0].owners, [ItemRef::Movie(second.id)]);
}

#[test]
fn one_bad_movie_undoes_the_whole_batch() {
    let (fixture, library) = with_library();
    let mut deleted = movie(&library, "Deleted", vec![]);
    deleted.id = MovieId(42);
    let error = fixture.store.save_movies(&[movie(&library, "Fine", vec![]), deleted]).unwrap_err();
    assert!(matches!(error, Error::ItemNotFound(ItemRef::Movie(MovieId(42)))));
    assert_eq!(fixture.store.movie_rows(None).unwrap().len(), 0);
}

#[test]
fn search_finds_titles_cast_and_directors() {
    let (fixture, library) = with_library();
    let saved = save(&fixture.store, &full_movie(&library));
    let text = "glass harbor\nder gläserne hafen\nida nordlund\nole brandt".to_owned();
    assert_eq!(fixture.store.movie_search_texts().unwrap(), [(saved.id, text)]);
}

#[test]
fn sets_keep_their_order_and_outlive_only_themselves() {
    let (fixture, library) = with_library();
    let store = &fixture.store;
    let ids = store.save_movies(&["One", "Two", "Three"].map(|title| movie(&library, title, vec![]))).unwrap();
    let mut set = MovieSet {
        id: MovieSetId::NEW,
        name: "Numbers".to_owned(),
        sort_name: None,
        plot: Some("They count.".to_owned()),
        ids: vec![id(Provider::Tmdb, "9")],
        locked: LockedFields::default(),
        movies: vec![ids[2], ids[0]],
        files: vec![],
    };
    set.id = store.save_movie_sets(&[set.clone()]).unwrap()[0];
    assert_eq!(store.movie_sets().unwrap(), [set.clone()]);

    // Joining from the side of the movie puts it behind the ones with a place.
    let mut second = store.movie(ids[1]).unwrap().unwrap();
    second.set_id = Some(set.id);
    save(store, &second);
    assert_eq!(store.movie_sets().unwrap()[0].movies, [ids[2], ids[0], ids[1]]);

    set.movies = vec![ids[0]];
    store.save_movie_sets(&[set.clone()]).unwrap();
    assert_eq!(store.movie_sets().unwrap(), [set.clone()]);

    store.remove_items(&[ItemRef::MovieSet(set.id)]).unwrap();
    assert!(store.movie_rows(None).unwrap().iter().all(|row| row.set_id.is_none()));
}
