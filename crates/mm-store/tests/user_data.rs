#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::{fixture, movie, saved_library};
use mm_domain::files::FileRole;
use mm_domain::ids::{ItemRef, MovieId, Timestamp};
use mm_domain::library::LibraryKind;
use mm_domain::rows::{RatingChange, UserData, UserDataChange};
use mm_store::Store;

const NINE: RatingChange = RatingChange { to: 9, from: None, rated: None };

fn of(store: &Store, id: MovieId) -> UserData {
    store.user_data().unwrap().into_iter().find(|data| data.item == ItemRef::Movie(id)).unwrap()
}

#[test]
fn a_rating_remembers_when_it_was_changed_and_taken_away() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Movies", LibraryKind::Movies);
    let mut rated = movie(&library, "Up", vec![common::file(&library, "Up/Up.mkv", FileRole::Video)]);
    rated.user.rating = Some(7.0);
    let id = store.save_movies(&[rated]).unwrap()[0];
    assert_eq!((of(store, id).rated, of(store, id).has_video), (None, true), "nobody knows when the NFO was written");

    let mut again = store.movie(id).unwrap().unwrap();
    again.user.watched = true;
    store.save_movies(&[again.clone()]).unwrap();
    assert_eq!(of(store, id).rated, None, "another change is no new rating");
    again.user.rating = Some(8.0);
    store.save_movies(&[again.clone()]).unwrap();
    assert!(of(store, id).rated.is_some());
    again.user.rating = None;
    store.save_movies(&[again]).unwrap();
    assert!(of(store, id).rated.is_some());
}

#[test]
fn a_rating_taken_over_from_a_merged_movie_does_not_get_younger() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Movies", LibraryKind::Movies);
    let mut rated = movie(&library, "Up", vec![]);
    rated.user.rating = Some(7.0);
    let id = store.save_movies(&[movie(&library, "Heat", vec![]), rated]).unwrap();
    let mut first = store.movie(id[0]).unwrap().unwrap();
    first.user.rating = Some(7.0);
    store.sort_movies(&first, None, &[ItemRef::Movie(id[1])]).unwrap();
    assert_eq!(store.movie(id[0]).unwrap().unwrap().user.rating, Some(7.0));
    assert_eq!(of(store, id[0]).rated, None, "nobody knows when it was rated");
    assert!(store.movie(id[1]).unwrap().is_none());
}

#[test]
fn what_happened_elsewhere_adds_to_what_is_known() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Movies", LibraryKind::Movies);
    let mut known = movie(&library, "Up", vec![]);
    (known.user.play_count, known.user.last_played) = (3, Some(Timestamp(50)));
    known.user.note = Some("mine".to_owned());
    let id = store.save_movies(&[known, movie(&library, "Heat", vec![])]).unwrap();
    let change = |id, last| UserDataChange { item: ItemRef::Movie(id), watched: Some((1, last)), rating: Some(NINE) };
    let gone = change(MovieId(99), None);
    let left = store.save_user_data(&[change(id[0], Some(Timestamp(40))), change(id[1], None), gone]).unwrap();
    assert_eq!(left, [ItemRef::Movie(MovieId(99))]);
    // Planned before the ratings came in.
    assert_eq!(store.save_user_data(&[change(id[0], None)]).unwrap(), [ItemRef::Movie(id[0])]);
    let user = store.movie(id[0]).unwrap().unwrap().user;
    assert_eq!((user.watched, user.play_count, user.last_played), (true, 3, Some(Timestamp(50))));
    assert_eq!((user.rating, user.note.as_deref()), (Some(9.0), Some("mine")));
    let user = store.movie(id[1]).unwrap().unwrap().user;
    assert_eq!((user.watched, user.play_count, user.last_played), (true, 1, None));
}
