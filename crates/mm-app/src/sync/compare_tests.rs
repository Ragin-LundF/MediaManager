use mm_domain::ids::{EpisodeId, MovieId, ShowId};
use mm_domain::metadata::Provider;
use mm_domain::tv::EpisodeNumber;

use super::*;

fn id(provider: Provider, value: &str) -> ExternalId {
    ExternalId { provider, value: value.to_owned() }
}

fn heat() -> UserData {
    UserData {
        item: ItemRef::Movie(MovieId(1)),
        library: LibraryId(1),
        title: "Heat".to_owned(),
        ids: vec![id(Provider::Tmdb, "949"), id(Provider::Imdb, "tt0113277")],
        number: None,
        shown_number: None,
        episode_ids: Vec::new(),
        show: None,
        videos: Vec::new(),
        watched: false,
        last_played: None,
        rating: None,
        rated: None,
        added: Timestamp(5),
        has_video: false,
    }
}

fn entry<T>(value: T) -> Entry<T> {
    Entry { ids: vec![id(Provider::Imdb, "tt0113277")], kind: EntryKind::Movie, value }
}

fn seen(plays: u32) -> Watched {
    Watched { plays, last: Some(Timestamp(7)) }
}

#[test]
fn watched_wins_in_the_chosen_direction() {
    let knows = Theirs { watched: vec![entry(seen(3))], ..Theirs::default() };
    let watched = UserData { watched: true, last_played: Some(Timestamp(9)), ..heat() };
    let sync = |ours: UserData, theirs: &Theirs, direction| {
        let plan = compare(&[ours], theirs, direction);
        (plan.here.first().and_then(|change| change.watched), plan.plays.first().map(|play| play.value.last))
    };
    let (from, to, both) = (SyncDirection::FromTrakt, SyncDirection::ToTrakt, SyncDirection::Both);
    let here = (Some((3, Some(Timestamp(7)))), None);
    assert_eq!([from, to, both].map(|way| sync(heat(), &knows, way)), [here, (None, None), here]);
    let there = (None, Some(Some(Timestamp(9))));
    let none = Theirs::default();
    assert_eq!([from, to, both].map(|way| sync(watched.clone(), &none, way)), [(None, None), there, there]);
    assert_eq!(sync(watched, &knows, both), (None, None), "it would count twice");
}

#[test]
fn the_newer_rating_wins() {
    // Rating and time here, rating and time there; what changes here, what there.
    let cases = [
        ((Some(8.), Some(20)), Some((6, Some(10))), (None, Some(8))),
        ((Some(8.), Some(5)), Some((6, Some(10))), (Some(6), None)),
        ((Some(8.), None), Some((6, Some(10))), (None, None)),
        ((Some(8.), Some(20)), Some((6, None)), (None, None)),
        ((Some(8.), None), None, (None, Some(8))),
        ((Some(7.8), Some(5)), Some((8, Some(10))), (None, None)),
        ((Some(8.), Some(5)), None, (None, Some(8))),
        ((None, None), Some((6, Some(10))), (Some(6), None)),
        ((None, Some(20)), Some((6, Some(10))), (None, None)),
        ((Some(0.), Some(5)), None, (None, None)),
    ];
    for ((rating, rated), theirs, expected) in cases {
        let ours = UserData { rating, rated: rated.map(Timestamp), ..heat() };
        let theirs = theirs.map(|(rating, at): (u8, Option<i64>)| entry(Rated { rating, at: at.map(Timestamp) }));
        let theirs = Theirs { ratings: theirs.into_iter().collect(), ..Theirs::default() };
        let plan = compare(&[ours], &theirs, SyncDirection::Both);
        let there = plan.ratings.first().map(|rating| rating.value.rating);
        assert_eq!(
            (plan.here.first().and_then(|change| change.rating).map(|rating| rating.to), there),
            expected,
            "{rating:?} {rated:?}"
        );
    }
}

#[test]
fn new_replaced_and_differing_ratings_are_counted_apart() {
    let count = |rating, rated: Option<i64>, theirs: Option<i64>, direction| {
        let ours = UserData { rating, rated: rated.map(Timestamp), ..heat() };
        let theirs = theirs.map(|at| entry(Rated { rating: 6, at: Some(Timestamp(at)) })).into_iter().collect();
        compare(&[ours], &Theirs { ratings: theirs, ..Theirs::default() }, direction).counts()
    };
    let (none, both) = (SyncCounts::default(), SyncDirection::Both);
    assert_eq!(count(None, None, Some(9), both), SyncCounts { rated_here: 1, ..none });
    assert_eq!(count(Some(8.), Some(5), Some(9), both), SyncCounts { replaced_here: 1, ..none });
    assert_eq!(count(Some(8.), Some(5), None, both), SyncCounts { rated_there: 1, ..none });
    assert_eq!(count(Some(8.), Some(12), Some(9), both), SyncCounts { replaced_there: 1, ..none });
    for direction in [SyncDirection::FromTrakt, SyncDirection::ToTrakt, both] {
        assert_eq!(count(Some(8.), None, Some(9), direction), SyncCounts { differing: 1, ..none });
    }
}

#[test]
fn a_title_in_two_libraries_is_sent_once_but_changed_twice() {
    let watched = UserData { watched: true, has_video: true, ..heat() };
    let copy = |data: &UserData| UserData { item: ItemRef::Movie(MovieId(2)), library: LibraryId(2), ..data.clone() };
    let plan = compare(&[watched.clone(), copy(&watched)], &Theirs::default(), SyncDirection::Both);
    assert_eq!((plan.plays.len(), plan.owned.len()), (1, 1));
    let theirs = Theirs { watched: vec![entry(seen(1))], collection: vec![entry(())], ..Theirs::default() };
    let plan = compare(&[heat(), copy(&heat())], &theirs, SyncDirection::Both);
    assert_eq!((plan.here.len(), plan.libraries.clone()), (2, vec![LibraryId(1), LibraryId(2)]));
    assert_eq!(compare(&[watched], &theirs, SyncDirection::Both).counts(), SyncCounts::default());
}

#[test]
fn shows_movies_and_episodes_with_the_same_id_are_not_mixed_up() {
    let number = |episode| EpisodeNumber { season: 1, episode };
    let episode = |id, number| UserData { item: ItemRef::Episode(EpisodeId(id)), number, ..heat() };
    let show = UserData { item: ItemRef::Show(ShowId(1)), ..heat() };
    let ours = [heat(), show, episode(1, Some(number(1))), episode(2, Some(number(2))), episode(3, None)];
    let watched = Entry { kind: EntryKind::Episode(number(2)), ..entry(seen(1)) };
    let plan = compare(&ours, &Theirs { watched: vec![watched], ..Theirs::default() }, SyncDirection::Both);
    assert_eq!(plan.here.iter().map(|change| change.item).collect::<Vec<_>>(), [ItemRef::Episode(EpisodeId(2))]);
}

#[test]
fn a_title_with_another_id_at_the_same_service_is_another_one() {
    let ids = |tmdb| vec![id(Provider::Imdb, "tt0113277"), id(Provider::Tmdb, tmdb)];
    let other = |tmdb| Entry { ids: ids(tmdb), ..entry(seen(1)) };
    let knows = |watched| Theirs { watched, ..Theirs::default() };
    let other_ids = [NotFound { title: "Heat".to_owned(), why: WhyNotFound::OtherIds }];
    let plan = compare(&[heat()], &knows(vec![other("1")]), SyncDirection::Both);
    assert_eq!((plan.is_empty(), plan.not_found()), (true, &other_ids[..]));
    // The right one there counts, wherever it is in the list.
    for both in [vec![other("1"), other("949")], vec![other("949"), other("1")]] {
        let plan = compare(&[heat()], &knows(both), SyncDirection::Both);
        assert_eq!((plan.here.len(), plan.not_found()), (1, &[][..]));
    }

    // Trakt would add a play to the other one at each sync.
    let ours = UserData { watched: true, rating: Some(8.), has_video: true, ..heat() };
    let rated = Entry { ids: ids("1"), ..entry(Rated { rating: 6, at: None }) };
    let owned = Entry { ids: ids("1"), ..entry(()) };
    for theirs in [
        knows(vec![other("1")]),
        Theirs { ratings: vec![rated], ..Theirs::default() },
        Theirs { collection: vec![owned], ..Theirs::default() },
    ] {
        let plan = compare(std::slice::from_ref(&ours), &theirs, SyncDirection::Both);
        assert_eq!((plan.counts(), plan.not_found()), (SyncCounts::default(), &other_ids[..]));
    }

    let number = |episode| EpisodeNumber { season: 1, episode };
    let episode = |item| UserData {
        item: ItemRef::Episode(EpisodeId(item)),
        number: Some(number(1)),
        title: "Dark".to_owned(),
        ..heat()
    };
    // Whatever is known of the show there: another episode, or the show itself.
    for kind in [EntryKind::Episode(number(1)), EntryKind::Episode(number(9)), EntryKind::Show] {
        let ours = [1, 2].map(|item| UserData { watched: true, rating: Some(8.), has_video: true, ..episode(item) });
        let there = Entry { kind, ..other("1") };
        let plan = compare(&ours, &knows(vec![there]), SyncDirection::Both);
        assert_eq!((plan.is_empty(), plan.not_found().len()), (true, 1), "{kind:?}");
    }
    // A movie with the ids of a show is none.
    let there = Entry { kind: EntryKind::Show, ..other("1") };
    assert_eq!(compare(std::slice::from_ref(&ours), &knows(vec![there]), SyncDirection::Both).plays.len(), 1);
}

#[test]
fn the_right_title_counts_even_if_the_other_one_is_known_too() {
    let of = |tmdb| vec![id(Provider::Imdb, "tt0113277"), id(Provider::Tmdb, tmdb)];
    let theirs = Theirs {
        watched: vec![Entry { ids: of("949"), ..entry(seen(1)) }],
        ratings: vec![Entry { ids: of("1"), ..entry(Rated { rating: 6, at: None }) }],
        ..Theirs::default()
    };
    let plan = compare(&[heat()], &theirs, SyncDirection::Both);
    let change = plan.here.first().map(|change| (change.watched.is_some(), change.rating));
    assert_eq!((change, plan.not_found()), (Some((true, None)), &[][..]));
}
