use mm_domain::ids::{EpisodeId, LibraryId, MediaFileId, MovieId, ShowId, Timestamp};
use mm_domain::metadata::Provider;
use mm_providers::{PlayedEpisode, Watched};

use super::*;

fn id(provider: Provider, value: &str) -> ExternalId {
    ExternalId { provider, value: value.to_owned() }
}

fn tmdb(value: &str) -> ExternalId {
    id(Provider::Tmdb, value)
}

fn tvdb(value: &str) -> ExternalId {
    id(Provider::Tvdb, value)
}

fn imdb(value: &str) -> ExternalId {
    id(Provider::Imdb, value)
}

const fn number(season: u32, episode: u32) -> EpisodeNumber {
    EpisodeNumber { season, episode }
}

fn movie(item: i64, ids: Vec<ExternalId>) -> UserData {
    UserData {
        item: ItemRef::Movie(MovieId(item)),
        library: LibraryId(item),
        title: "Heat".to_owned(),
        ids,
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
        has_video: true,
    }
}

/// Of a show with the id 7 at `TheTVDB`, with a video of its own.
fn episode(item: i64, number: EpisodeNumber, own: Vec<ExternalId>) -> UserData {
    UserData {
        item: ItemRef::Episode(EpisodeId(item)),
        number: Some(number),
        shown_number: Some(number),
        episode_ids: own,
        show: Some(ShowId(1)),
        videos: vec![MediaFileId(item)],
        ..movie(1, vec![tvdb("7")])
    }
}

fn played_movie(ids: Vec<ExternalId>) -> Play {
    Play { title: "Heat (1995)".to_owned(), ids, episode: None, watched: Watched { plays: 1, last: None } }
}

/// Of the show with the id 7 at `TheTVDB`.
fn played(number: EpisodeNumber, own: Vec<ExternalId>) -> Play {
    let episode = Some(PlayedEpisode { number: Some(number), ids: own, last: None });
    Play { title: "Dark".to_owned(), episode, ..played_movie(vec![tvdb("7")]) }
}

/// A file with episodes from `first` to `last`.
fn played_file(first: EpisodeNumber, last: u32, own: Vec<ExternalId>) -> Play {
    let episode = Some(PlayedEpisode { number: Some(first), ids: own, last: Some(last) });
    Play { episode, ..played(first, Vec::new()) }
}

const NOTHING: [i64; 0] = [];

/// The items that become watched.
fn found(ours: &[UserData], plays: &[Play]) -> Vec<i64> {
    let item = |change: &UserDataChange| match change.item {
        ItemRef::Movie(MovieId(id)) | ItemRef::Episode(EpisodeId(id)) => id,
        _ => 0,
    };
    compare_plays(ours, plays).here.iter().map(item).collect()
}

#[test]
fn all_copies_of_a_movie_are_found_by_any_id_but_never_by_the_title() {
    let (number_there, title_there) = (tmdb("949"), imdb("tt0113277"));
    let watched = UserData { watched: true, ..movie(4, vec![number_there.clone()]) };
    let ours =
        [movie(1, vec![number_there.clone()]), movie(2, vec![title_there.clone()]), movie(3, Vec::new()), watched];
    let mut again = played_movie(vec![number_there.clone()]);
    again.watched = Watched { plays: 3, last: Some(Timestamp(9)) };
    let plays = [played_movie(vec![number_there, title_there]), again, played_movie(Vec::new())];
    assert_eq!(found(&ours, &plays), [1, 2]);
    let plan = compare_plays(&ours, &plays);
    assert_eq!(plan.here[0].watched, Some((3, Some(Timestamp(9)))), "the server has two copies");
    assert_eq!(plan.libraries, [LibraryId(1), LibraryId(2)]);
    assert_eq!(plan.not_found.len(), 1);
}

#[test]
fn a_movie_with_another_id_at_the_same_service_is_another_one() {
    let ours = [movie(1, vec![tmdb("1"), imdb("tt1")]), movie(2, vec![imdb("tt1")])];
    assert_eq!(found(&ours, &[played_movie(vec![tmdb("2"), imdb("tt1")])]), [2]);
    assert_eq!(found(&ours[..1], &[played_movie(vec![tmdb("2"), imdb("tt1")])]), NOTHING);
}

#[test]
fn an_episode_is_found_by_its_own_ids_first() {
    // Aired in the other order than on DVD, which this show uses.
    let first = UserData { number: Some(number(1, 2)), ..episode(1, number(1, 1), vec![tmdb("102")]) };
    let second = UserData { number: Some(number(1, 1)), ..episode(2, number(1, 2), vec![tmdb("101")]) };
    let ours = [first, second, episode(3, number(1, 3), Vec::new()), episode(4, number(1, 4), vec![tmdb("104")])];
    assert_eq!(found(&ours, &[played(number(1, 1), vec![tmdb("101")])]), [2]);
    assert_eq!(found(&ours, &[played(number(1, 3), vec![tmdb("101")])]), [2], "and not the third one too");
    assert_eq!(found(&ours, &[played(number(1, 4), vec![tmdb("999")])]), NOTHING, "another episode with this number");
    assert_eq!(found(&ours, &[played(number(1, 4), vec![imdb("tt104")])]), [4], "nothing speaks against it");
    let contradicting = [played(number(1, 9), vec![tmdb("104"), imdb("tt9")])];
    let ours = [episode(4, number(1, 4), vec![tmdb("104"), imdb("tt104")])];
    assert_eq!(found(&ours, &contradicting), NOTHING);
}

#[test]
fn an_id_of_the_show_is_not_one_of_the_episode() {
    let series = imdb("tt7");
    let ours = |ids_of_show: Vec<ExternalId>| {
        let episode = |item: i64| {
            let own = vec![tvdb(&format!("7{item}")), series.clone()];
            let number = number(1, u32::try_from(item).unwrap());
            UserData { ids: ids_of_show.clone(), ..episode(item, number, own) }
        };
        [episode(1), episode(2), episode(3)]
    };
    let play = |own| Play { ids: vec![tvdb("7"), series.clone()], ..played(number(1, 1), own) };
    for ids_of_show in [vec![tvdb("7"), series.clone()], vec![tvdb("7")]] {
        let ours = ours(ids_of_show);
        assert_eq!(found(&ours, &[play(vec![tvdb("71"), series.clone()])]), [1]);
        assert_eq!(found(&ours, &[play(vec![series.clone()])]), [1], "by its number");
    }
}

#[test]
fn a_number_counts_only_when_it_means_the_same_episode_in_both_orders() {
    // "One" was aired first; on DVD, whose order the show has now, it is the second one. The files still have the old names.
    let one = UserData { number: Some(number(1, 1)), ..episode(1, number(1, 2), Vec::new()) };
    let two = UserData { number: Some(number(1, 2)), ..episode(2, number(1, 1), Vec::new()) };
    let ours = [one, two, episode(3, number(1, 3), Vec::new())];
    assert_eq!(found(&ours, &[played(number(1, 1), Vec::new())]), NOTHING);
    assert_eq!(found(&ours, &[played(number(1, 3), Vec::new())]), [3]);
    // Without a number for the DVD it is shown with the aired one, which another episode has there.
    let moved = UserData { number: Some(number(1, 5)), ..episode(4, number(1, 3), Vec::new()) };
    assert_eq!(found(&[ours[2].clone(), moved], &[played(number(1, 3), Vec::new())]), NOTHING);
}

#[test]
fn the_show_of_a_number_is_found_by_its_ids() {
    let copy = UserData { show: Some(ShowId(2)), library: LibraryId(2), ..episode(2, number(1, 1), Vec::new()) };
    let ours = [episode(1, number(1, 1), Vec::new()), copy];
    assert_eq!(found(&ours, &[played(number(1, 1), Vec::new())]), [1, 2]);
    let of = |ids| Play { ids, ..played(number(1, 1), Vec::new()) };
    assert_eq!(found(&ours, &[of(vec![tvdb("8")]), of(Vec::new())]), NOTHING);
    // The movie with the id of the show.
    assert_eq!(found(&ours, &[played_movie(vec![tvdb("7")])]), NOTHING);
    let mut both = ours;
    both[0].ids.push(tmdb("70"));
    assert_eq!(found(&both[..1], &[of(vec![tvdb("7"), tmdb("71")])]), NOTHING, "another show");
}

#[test]
fn specials_are_numbered_differently_by_each_service() {
    let special = [episode(1, number(0, 5), vec![tmdb("105")])];
    assert_eq!(found(&special, &[played(number(0, 5), vec![tvdb("75")])]), NOTHING);
    assert_eq!(found(&special, &[played(number(0, 5), Vec::new())]), [1]);
    assert_eq!(found(&special, &[played(number(0, 5), vec![tmdb("105")])]), [1]);
    let two = [episode(1, number(0, 5), Vec::new()), episode(2, number(0, 6), vec![tmdb("106")])];
    assert_eq!(found(&two, &[played_file(number(0, 5), 6, vec![tvdb("75")])]), [1]);
}

#[test]
fn a_file_with_several_episodes_has_not_always_all_in_between() {
    let own = |episode: u32| vec![tmdb(&format!("10{episode}"))];
    let ours: Vec<_> = (3..=7_u32).map(|n| episode(i64::from(n), number(1, n), own(n))).collect();
    let next = [played_file(number(1, 3), 4, own(3))];
    assert_eq!(found(&ours, &next), [3, 4]);
    assert_eq!(found(&ours[1..], &next), [4], "the first one is not here");
    let wide = [played_file(number(1, 3), 7, own(3))];
    assert_eq!(found(&ours, &wide), [3], "in files of their own");
    let in_one_file = |numbers: &[usize]| {
        let mut ours = ours.clone();
        for n in numbers {
            ours[n - 3].videos = vec![MediaFileId(99)];
        }
        ours
    };
    assert_eq!(found(&in_one_file(&[3, 7]), &wide), [3, 7]);
    assert_eq!(found(&in_one_file(&[3, 4, 5, 6, 7]), &wide), [3, 4, 5, 6, 7]);
    // The numbers of the server are others.
    assert_eq!(found(&ours, &[played_file(number(1, 3), 4, own(9))]), NOTHING);
    assert_eq!(found(&ours, &[played_file(number(1, 3), 4, own(6))]), [6]);
}

#[test]
fn what_is_not_found_says_why() {
    let moved = UserData { number: Some(number(1, 5)), ..episode(3, number(1, 3), Vec::new()) };
    let ours = [movie(1, vec![tmdb("1"), imdb("tt1")]), episode(2, number(1, 2), vec![tmdb("102")]), moved];
    let plays = [
        played_movie(vec![tmdb("2"), imdb("tt1")]),
        played_file(number(1, 1), 3, Vec::new()),
        played(number(1, 2), vec![tmdb("9")]),
    ];
    let plan = compare_plays(&ours, &plays);
    let lines: Vec<_> = plan.not_found.iter().map(|missing| (missing.title.as_str(), missing.why)).collect();
    let expected = [
        ("Dark S01E01", WhyNotFound::Missing),
        ("Dark S01E02", WhyNotFound::UnsureNumber),
        ("Dark S01E02", WhyNotFound::OtherIds),
        ("Dark S01E03", WhyNotFound::UnsureNumber),
        ("Heat (1995)", WhyNotFound::OtherIds),
    ];
    assert_eq!(lines, expected);
    assert!(plan.is_empty());
}

#[test]
fn the_id_of_the_show_in_all_its_episodes_is_not_theirs() {
    // The show itself has another id here, so nothing but the repetition tells.
    let ours: Vec<_> = (1..=5).map(|item| episode(i64::from(item), number(1, item), vec![imdb("tt7")])).collect();
    let mut play = played(number(1, 1), vec![imdb("tt101")]);
    play.ids.push(imdb("tt7"));
    assert_eq!(found(&ours, &[play]), [1]);
    // Nor when the server has it in an episode.
    assert_eq!(found(&ours, &[played(number(1, 1), vec![imdb("tt7")])]), [1]);
}
