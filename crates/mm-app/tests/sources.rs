//! One title from several sources.

#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::world::{id, in_set, movie, picture, show};
use common::{Fixture, movies_in, scrape, wait};
use mm_app::{Error, Files, ProviderError, ScrapeOptions};
use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::{ErrorCode, JobState};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockableField;
use mm_domain::metadata::{Provider, Rating};
use mm_domain::rows::MovieRow;
use mm_domain::scraped::{ScrapedMovie, ScrapedMovieSet, ScrapedSeason, ScrapedShow};
use mm_domain::tv::EpisodeNumbers;
use time::macros::date;

const HEAT: (&str, &str) = ("Heat (1995)/Heat (1995).mkv", "video");

/// TMDB knows the id at `IMDb`, but no tagline.
fn heat() -> ScrapedMovie {
    let mut heat = movie("949", "Heat", 1995);
    heat.metadata.ids.push(id(Provider::Imdb, "tt0113277"));
    heat
}

/// TheTVDB is found by the id at `IMDb` only.
fn heat_at_tvdb() -> ScrapedMovie {
    let mut heat = movie("", "Heat at TheTVDB", 1996);
    heat.metadata.ids = vec![id(Provider::Tvdb, "148"), id(Provider::Imdb, "tt0113277")];
    heat.metadata.tagline = Some("A tagline".to_owned());
    heat.metadata.studios = vec!["A studio".to_owned()];
    heat.artwork = vec![from(Provider::Tvdb, ArtworkKind::Poster, "https://images.test/tvdb-poster.jpg")];
    heat
}

fn from(provider: Provider, kind: ArtworkKind, url: &str) -> ArtworkCandidate {
    ArtworkCandidate { provider, ..picture(kind, url) }
}

fn rating(provider: Provider, value: f32, max: f32) -> Rating {
    Rating { provider, value, max, votes: 0 }
}

fn with_two_sources() -> (Fixture, LibraryId) {
    let (fixture, library) = movies_in(&[HEAT]);
    fixture.add_key("tvdb");
    fixture.change_settings(|scrape| scrape.movie_providers = vec![Provider::Tmdb, Provider::Tvdb]);
    fixture.world.add_movie(heat());
    fixture.world.add_tvdb_movie(heat_at_tvdb());
    (fixture, library)
}

#[test]
fn further_sources_fill_only_what_is_empty() {
    let (fixture, library) = with_two_sources();
    assert_eq!(scrape(&fixture, library, "Heat"), []);
    let heat = fixture.movie(library, "Heat");
    assert_eq!((heat.metadata.year, heat.metadata.plot.as_deref()), (Some(1995), Some("What happens in Heat.")));
    assert_eq!(heat.metadata.tagline.as_deref(), Some("A tagline"));
    assert_eq!(heat.metadata.studios, ["A studio"]);
    let ids = [id(Provider::Tmdb, "949"), id(Provider::Imdb, "tt0113277"), id(Provider::Tvdb, "148")];
    assert_eq!(heat.metadata.ids, ids);
    // The id TMDB told led to TheTVDB; its own one does not lead there.
    let to_tvdb: Vec<_> =
        fixture.world.requests().into_iter().filter(|(source, _)| *source == Provider::Tvdb).collect();
    assert_eq!(to_tvdb, [(Provider::Tvdb, "949".to_owned()), (Provider::Tvdb, "tt0113277".to_owned())]);

    // Now its own id is known and comes first.
    scrape(&fixture, library, "Heat");
    let to_tvdb: Vec<_> =
        fixture.world.requests().into_iter().filter(|(source, _)| *source == Provider::Tvdb).collect();
    assert_eq!(to_tvdb, [(Provider::Tvdb, "148".to_owned())]);
}

#[test]
fn locked_fields_stay_empty() {
    let (fixture, library) = with_two_sources();
    let options = ScrapeOptions { skipped: [LockableField::Tagline].into(), ..ScrapeOptions::default() };
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    assert_eq!(fixture.finish(fixture.app.start_scrape(library, vec![item], options, Files::Write)), []);
    let heat = fixture.movie(library, "Heat");
    assert_eq!((heat.metadata.tagline, heat.metadata.studios.len()), (None, 1));
}

#[test]
fn another_title_at_a_further_source_is_not_mixed_in() {
    let (fixture, library) = with_two_sources();
    fixture.world.change_movies(|movies| movies[0].metadata.ids.push(id(Provider::Tvdb, "7")));
    let mut wrong = heat_at_tvdb();
    wrong.metadata.ids = vec![id(Provider::Tvdb, "7"), id(Provider::Imdb, "tt9999999")];
    fixture.world.add_tvdb_movie(wrong);
    assert_eq!(scrape(&fixture, library, "Heat"), []);
    assert_eq!(fixture.movie(library, "Heat").metadata.tagline, None);
}

#[test]
fn a_failing_source_does_not_fail_the_match_and_is_told_once() {
    let (fixture, library) = movies_in(&[HEAT, ("Ronin (1998)/Ronin (1998).mkv", "video")]);
    for key in ["tvdb", "fanarttv", "omdb"] {
        fixture.add_key(key);
    }
    fixture.change_settings(|scrape| scrape.movie_providers = vec![Provider::Tmdb, Provider::Tvdb]);
    fixture.world.add_movie(heat());
    let mut ronin = movie("8195", "Ronin", 1998);
    ronin.metadata.ids.push(id(Provider::Imdb, "tt0122690"));
    fixture.world.add_movie(ronin);
    fixture.world.break_source(Provider::Tvdb, ProviderError::RejectedKey);
    fixture.world.break_source(Provider::Omdb, ProviderError::RateLimited);
    fixture.world.break_source(Provider::FanartTv, ProviderError::Offline);

    let items: Vec<ItemRef> =
        ["Heat", "Ronin"].iter().map(|title| ItemRef::Movie(fixture.movie(library, title).id)).collect();
    let problems = fixture.finish(fixture.app.start_scrape(library, items, ScrapeOptions::default(), Files::Write));
    let expected = [("TheTVDB", ErrorCode::Unauthorized), ("OMDb", ErrorCode::RateLimited)];
    for (label, code) in expected {
        assert_eq!(problems.iter().filter(|problem| **problem == (label.to_owned(), code)).count(), 1, "{problems:?}");
    }
    assert_eq!(problems.len(), 3, "{problems:?}");
    for title in ["Heat", "Ronin"] {
        assert_eq!(fixture.movie(library, title).metadata.ids.len(), 2, "{title} is matched");
    }
}

#[test]
fn a_picked_match_takes_from_all_sources_too() {
    let (fixture, library) = with_two_sources();
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    fixture.world.break_source(Provider::FanartTv, ProviderError::Unavailable);
    fixture.add_key("fanarttv");
    let applied = fixture.app.apply_match(item, id(Provider::Tmdb, "949"), ScrapeOptions::default(), Files::Write);
    assert_eq!(wait(applied).unwrap(), []);
    assert_eq!(fixture.movie(library, "Heat").metadata.tagline.as_deref(), Some("A tagline"));
}

#[test]
fn the_user_chooses_where_texts_images_and_the_main_rating_come_from() {
    let (fixture, library) = with_two_sources();
    fixture.add_key("omdb");
    fixture.add_key("fanarttv");
    fixture.world.change_movies(|movies| movies[0].metadata.ratings = vec![rating(Provider::Tmdb, 7.9, 10.0)]);
    fixture.world.rate("tt0113277", &[(Provider::Imdb, 8.3, 10.0), (Provider::RottenTomatoes, 88.0, 100.0)]);
    let poster = from(Provider::FanartTv, ArtworkKind::Poster, "https://images.test/fanart-poster.jpg");
    fixture.world.set_fanart(ScrapedShow { artwork: vec![poster], ..ScrapedShow::default() });
    fixture.change_settings(|scrape| {
        scrape.text_provider = Some(Provider::Tvdb);
        scrape.main_rating = Some(Provider::RottenTomatoes);
        scrape.artwork_providers = vec![Provider::FanartTv, Provider::Tmdb];
    });
    assert_eq!(scrape(&fixture, library, "Heat"), []);

    let heat = fixture.movie(library, "Heat at TheTVDB");
    assert_eq!(heat.metadata.plot.as_deref(), Some("What happens in Heat at TheTVDB."));
    assert_eq!(heat.metadata.year, Some(1995), "only texts");
    let ratings: Vec<_> = heat.metadata.ratings.iter().map(|rating| rating.provider.clone()).collect();
    assert_eq!(ratings, [Provider::RottenTomatoes, Provider::Tmdb, Provider::Imdb]);

    let images = wait(fixture.app.artwork_candidates(ItemRef::Movie(heat.id))).unwrap();
    let posters = images.iter().filter(|image| image.kind == ArtworkKind::Poster);
    let posters: Vec<_> = posters.map(|image| image.url.rsplit('/').next().unwrap()).collect();
    assert_eq!(posters, ["fanart-poster.jpg", "949-poster.jpg", "tvdb-poster.jpg"]);
    assert!(fixture.world.downloads().contains(&"https://images.test/fanart-poster.jpg".to_owned()));
    assert!(!fixture.world.downloads().contains(&"https://images.test/949-poster.jpg".to_owned()));
}

#[test]
fn without_their_keys_no_further_source_is_asked() {
    let (fixture, library) = movies_in(&[HEAT]);
    fixture.change_settings(|scrape| scrape.movie_providers = vec![Provider::Tvdb, Provider::Tmdb]);
    fixture.world.add_movie(heat());
    assert_eq!(scrape(&fixture, library, "Heat"), []);
    assert!(fixture.world.requests().iter().all(|(source, _)| *source == Provider::Tmdb));
    for provider in [Provider::Tvdb, Provider::FanartTv, Provider::Omdb] {
        let answer = wait(fixture.app.test_api_key(provider));
        assert!(matches!(answer, Err(Error::Provider(ProviderError::MissingKey))), "{answer:?}");
    }
}

#[test]
fn a_test_tells_a_rejected_key_from_an_unknown_title() {
    let (fixture, _) = movies_in(&[]);
    for key in ["tvdb", "fanarttv", "omdb"] {
        fixture.add_key(key);
    }
    for provider in [Provider::Tvdb, Provider::FanartTv, Provider::Omdb] {
        assert!(wait(fixture.app.test_api_key(provider.clone())).is_ok(), "{provider:?} accepts the key");
        fixture.world.break_source(provider.clone(), ProviderError::RejectedKey);
        let answer = wait(fixture.app.test_api_key(provider));
        assert!(matches!(answer, Err(Error::Provider(ProviderError::RejectedKey))), "{answer:?}");
    }
}

fn series() -> (Fixture, LibraryId, ItemRef) {
    let fixture = common::fixture().with_key();
    for episode in 1..=3 {
        fixture.write(&format!("Series/Dark (2017)/Season 1/Dark S01E0{episode}.mkv"), "video");
    }
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    fixture.add_key("tvdb");
    let row = wait(fixture.app.shows(Some(library))).unwrap().remove(0);
    (fixture, library, ItemRef::Show(row.id))
}

#[test]
fn episodes_are_filled_unless_the_sources_count_differently() {
    let (fixture, library, item) = series();
    fixture.change_settings(|scrape| scrape.tv_providers = vec![Provider::Tmdb, Provider::Tvdb]);
    fixture.add_key("fanarttv");
    let mut dark =
        show(id(Provider::Tmdb, "70523"), "Dark", 2017, &[(1, 1, "Secrets"), (1, 2, "Folge 2"), (1, 3, "Past")]);
    dark.metadata.ids.push(id(Provider::Tvdb, "334824"));
    let days = [date!(2017 - 12 - 01), date!(2017 - 12 - 01), date!(2017 - 12 - 08)];
    for (episode, day) in dark.episodes.iter_mut().zip(days) {
        episode.metadata.first_aired = Some(day);
    }
    fixture.world.add_tmdb_show(dark);
    let titles = [(1, 1, "One"), (1, 2, "Lies"), (1, 3, "Another one"), (1, 4, "Four")];
    let mut dark = show(id(Provider::Tvdb, "334824"), "Dark at TheTVDB", 2017, &titles);
    for (number, episode) in (1..).zip(&mut dark.episodes) {
        episode.numbers = EpisodeNumbers { absolute: Some(number), ..episode.numbers };
        episode.metadata.plot = Some(format!("Plot {number}"));
        episode.metadata.first_aired = Some(date!(2017 - 12 - 02));
    }
    fixture.world.add_tvdb_show(dark);
    let poster = from(Provider::FanartTv, ArtworkKind::Banner, "https://images.test/fanart-season.jpg");
    let seasons = vec![ScrapedSeason { number: 1, artwork: vec![poster], ..ScrapedSeason::default() }];
    fixture.world.set_fanart(ScrapedShow { seasons, ..ScrapedShow::default() });

    assert_eq!(
        fixture.finish(fixture.app.start_scrape(library, vec![item], ScrapeOptions::default(), Files::Write)),
        []
    );
    let ItemRef::Show(show) = item else { unreachable!() };
    let store = fixture.store();
    assert_eq!(store.show(show).unwrap().unwrap().metadata.title, "Dark");
    let episodes = store.episodes(show).unwrap();
    let episodes: Vec<_> = episodes
        .iter()
        .map(|episode| {
            let metadata = &episode.metadata;
            (metadata.title.as_str(), metadata.plot.as_deref(), episode.numbers.absolute)
        })
        .collect();
    // The third one was on another day, so it is another episode. TMDB alone says that there are three.
    let expected = [("Secrets", Some("Plot 1"), Some(1)), ("Lies", Some("Plot 2"), Some(2)), ("Past", None, None)];
    assert_eq!(episodes, expected);

    let season = ItemRef::Season(store.seasons(show).unwrap()[0].id);
    let images = wait(fixture.app.artwork_candidates(season)).unwrap();
    assert_eq!(images.last().unwrap().provider, Provider::FanartTv);
}

#[test]
fn an_update_changes_nothing_but_ratings() {
    let (fixture, library) = movies_in(&[HEAT, ("Ronin (1998)/Ronin (1998).mkv", "video")]);
    fixture.add_key("omdb");
    fixture.world.add_movie(heat());
    fixture.world.rate("tt0113277", &[(Provider::Imdb, 8.2, 10.0)]);
    scrape(&fixture, library, "Heat");
    let before = fixture.movie(library, "Heat");

    fixture.world.change_movies(|movies| {
        movies[0].metadata.plot = Some("A new plot".to_owned());
        movies[0].metadata.ratings = vec![rating(Provider::Tmdb, 7.9, 10.0)];
    });
    fixture.world.rate("tt0113277", &[(Provider::Imdb, 8.3, 10.0)]);
    let all = |fixture: &Fixture| {
        ["Heat", "Ronin"].iter().map(|title| ItemRef::Movie(fixture.movie(library, title).id)).collect::<Vec<_>>()
    };
    let job = fixture.app.start_rating_update(library, all(&fixture), Files::Write);
    assert_eq!(fixture.finish(job), [("Ronin".to_owned(), ErrorCode::NoMatch)], "it has no id to ask for");
    let mut expected = before.clone();
    expected.metadata.ratings = vec![rating(Provider::Imdb, 8.3, 10.0), rating(Provider::Tmdb, 7.9, 10.0)];
    let after = fixture.movie(library, "Heat");
    assert_eq!(after.metadata, expected.metadata);
    assert_eq!(after.locked, before.locked);
    assert!(fixture.read("Movies/Heat (1995)/Heat (1995).nfo").contains("8.3"), "the NFO file is written too");

    // The user may want them in the app only.
    let nfo = fixture.read("Movies/Heat (1995)/Heat (1995).nfo");
    fixture.world.rate("tt0113277", &[(Provider::Imdb, 8.4, 10.0)]);
    fixture.finish(fixture.app.start_rating_update(library, all(&fixture), Files::AppOnly));
    expected.metadata.ratings[0].value = 8.4;
    let after = fixture.movie(library, "Heat");
    assert_eq!(after.metadata.ratings, expected.metadata.ratings);
    assert_eq!(fixture.read("Movies/Heat (1995)/Heat (1995).nfo"), nfo);

    // Locked ones stay.
    let mut locked = after.clone();
    locked.locked.fields.insert(LockableField::Ratings);
    fixture.store().save_movies(std::slice::from_ref(&locked)).unwrap();
    fixture.world.rate("tt0113277", &[(Provider::Imdb, 1.0, 10.0)]);
    fixture.finish(fixture.app.start_rating_update(library, all(&fixture), Files::Write));
    assert_eq!(fixture.movie(library, "Heat").metadata.ratings, expected.metadata.ratings);
}

#[test]
fn an_update_of_a_show_includes_its_episodes() {
    let (fixture, library, item) = series();
    let mut dark = show(id(Provider::Tmdb, "70523"), "Dark", 2017, &[(1, 1, "Secrets"), (1, 2, "Lies")]);
    fixture.world.add_tmdb_show(dark.clone());
    fixture.finish(fixture.app.start_scrape(library, vec![item], ScrapeOptions::default(), Files::Write));
    let ItemRef::Show(show) = item else { unreachable!() };
    let store = fixture.store();
    let titles = || {
        let episodes = store.episodes(show).unwrap().into_iter();
        episodes.map(|episode| (episode.metadata.title, episode.metadata.ratings)).collect::<Vec<_>>()
    };
    let mut expected = titles();

    dark.metadata.ratings = vec![rating(Provider::Tmdb, 8.4, 10.0)];
    dark.episodes[1].metadata.title = "Renamed".to_owned();
    dark.episodes[1].metadata.ratings = vec![rating(Provider::Tmdb, 9.0, 10.0)];
    fixture.world.replace_tmdb_show(dark);
    assert_eq!(fixture.finish(fixture.app.start_rating_update(library, vec![item], Files::Write)), []);
    expected[1].1 = vec![rating(Provider::Tmdb, 9.0, 10.0)];
    assert_eq!(titles(), expected);
    assert_eq!(store.show(show).unwrap().unwrap().metadata.ratings, [rating(Provider::Tmdb, 8.4, 10.0)]);
}

#[test]
fn an_update_without_any_key_says_so() {
    let (fixture, library) = movies_in(&[HEAT]);
    fixture.world.add_movie(heat());
    scrape(&fixture, library, "Heat");
    fixture.secrets.0.lock().unwrap().clear();
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    let job = fixture.app.start_rating_update(library, vec![item], Files::Write);
    assert_eq!(fixture.end_of(job), JobState::Failed);
    assert_eq!(fixture.app.job_errors(job)[0].code, ErrorCode::Unauthorized);
}

#[test]
fn a_picked_title_takes_nothing_from_the_wrong_one_before() {
    let (fixture, library) = with_two_sources();
    let mut wrong = movie("1", "Wrong", 1995);
    wrong.metadata.tagline = Some("Of the wrong film".to_owned());
    wrong.metadata.countries = vec!["XX".to_owned()];
    fixture.world.add_movie(wrong);
    // TheTVDB knows no other id of it.
    fixture.world.change_tvdb_movies(|movies| {
        movies[0].metadata.ids.truncate(1);
        movies[0].metadata.tagline = None;
    });
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    // No artwork: its job would save the movie while the test does.
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    let pick = |id| wait(fixture.app.apply_match(item, id, options.clone(), Files::Write)).unwrap();
    pick(id(Provider::Tmdb, "1"));
    let mut movie = fixture.movie(library, "Wrong");
    movie.metadata.genres = vec!["Mine".to_owned()];
    movie.locked.fields.insert(LockableField::Genres);
    fixture.store().save_movies(std::slice::from_ref(&movie)).unwrap();
    fixture.world.requests();

    fixture.change_settings(|scrape| scrape.movie_providers = vec![Provider::Tvdb, Provider::Tmdb]);
    pick(id(Provider::Tvdb, "148"));
    let heat = fixture.movie(library, "Heat at TheTVDB");
    assert_eq!(heat.metadata.ids, [id(Provider::Tvdb, "148")]);
    assert_eq!((heat.metadata.tagline, heat.metadata.countries.len()), (None, 0));
    assert_eq!(heat.metadata.genres, ["Mine"], "it is locked");
    assert!(!fixture.world.requests().contains(&(Provider::Tmdb, "1".to_owned())));

    // Also when only empty fields are filled, the ids are those of the picked title.
    pick(id(Provider::Tvdb, "148"));
    fixture.change_settings(|scrape| scrape.movie_providers = vec![Provider::Tmdb]);
    let options = ScrapeOptions { only_empty: true, ..options.clone() };
    wait(fixture.app.apply_match(item, id(Provider::Tmdb, "949"), options, Files::Write)).unwrap();
    let ids = fixture.movie(library, "Heat at TheTVDB").metadata.ids;
    assert_eq!(ids, [id(Provider::Tmdb, "949"), id(Provider::Imdb, "tt0113277")]);
}

#[test]
fn a_picked_show_takes_nothing_from_the_wrong_one_before() {
    let (fixture, library, item) = series();
    let mut wrong = show(id(Provider::Tmdb, "1"), "Wrong", 2017, &[(1, 1, "Wrong one"), (1, 2, "Wrong two")]);
    wrong.metadata.tagline = Some("Of the wrong show".to_owned());
    fixture.world.add_tmdb_show(wrong);
    fixture.world.add_tvdb_show(show(id(Provider::Tvdb, "334824"), "Dark", 2017, &[(1, 1, "Secrets")]));
    wait(fixture.app.apply_match(item, id(Provider::Tmdb, "1"), ScrapeOptions::default(), Files::Write)).unwrap();
    fixture.change_settings(|scrape| scrape.tv_providers = vec![Provider::Tvdb, Provider::Tmdb]);
    wait(fixture.app.apply_match(item, id(Provider::Tvdb, "334824"), ScrapeOptions::default(), Files::Write)).unwrap();
    let row = wait(fixture.app.shows(Some(library))).unwrap().remove(0);
    let show = fixture.store().show(row.id).unwrap().unwrap();
    assert_eq!((show.metadata.ids, show.metadata.tagline), (vec![id(Provider::Tvdb, "334824")], None));
    let episodes = fixture.store().episodes(row.id).unwrap();
    assert!(episodes.iter().all(|episode| !episode.metadata.title.starts_with("Wrong")), "{episodes:?}");
}

#[test]
fn a_source_without_a_connection_is_told_and_not_tried_again_and_again() {
    let (fixture, library) = movies_in(&[HEAT]);
    for key in ["fanarttv", "omdb"] {
        fixture.add_key(key);
        fixture
            .world
            .break_source(if key == "omdb" { Provider::Omdb } else { Provider::FanartTv }, ProviderError::Offline);
    }
    fixture.world.add_movie(in_set(heat(), "9", "Heat Collection"));
    let set = ScrapedMovieSet {
        ids: vec![id(Provider::Tmdb, "9")],
        name: "Heat Collection".to_owned(),
        ..ScrapedMovieSet::default()
    };
    fixture.world.add_set(set);
    let expected =
        |names: &[&str]| -> Vec<_> { names.iter().map(|name| ((*name).to_owned(), ErrorCode::Network)).collect() };
    let asked = |fixture: &Fixture, source: Provider| {
        fixture.world.requests().iter().filter(|(asked, _)| *asked == source).count()
    };
    assert_eq!(scrape(&fixture, library, "Heat"), expected(&["fanart.tv", "OMDb"]));
    fixture.world.requests();

    let heat = fixture.movie(library, "Heat");
    let job = fixture.app.start_rating_update(library, vec![ItemRef::Movie(heat.id)], Files::Write);
    assert_eq!(fixture.finish(job), expected(&["OMDb"]));
    assert_eq!(asked(&fixture, Provider::Omdb), 1);
    let sets = fixture.store().movie_sets().unwrap();
    for item in [ItemRef::Movie(heat.id), ItemRef::MovieSet(sets[0].id)] {
        let job = fixture.app.start_artwork(library, vec![item], None);
        assert_eq!(fixture.finish(job), expected(&["fanart.tv"]), "{item:?}");
        assert_eq!(asked(&fixture, Provider::FanartTv), 1, "{item:?}");
    }
}

#[test]
fn a_short_outage_does_not_end_a_source() {
    let files: Vec<(String, String)> =
        (0..40).map(|number| (format!("Movie{number} (1995)/a.mkv"), format!("video {number}"))).collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(path, text)| (path.as_str(), text.as_str())).collect();
    let (fixture, library) = movies_in(&files);
    fixture.add_key("omdb");
    for number in 0..40 {
        let mut movie = movie(&number.to_string(), &format!("Movie{number}"), 1995);
        let imdb = format!("tt{number}");
        fixture.world.rate(&imdb, &[(Provider::Imdb, 5.0, 10.0)]);
        movie.metadata.ids.push(id(Provider::Imdb, &imdb));
        fixture.world.add_movie(movie);
    }
    let items: Vec<ItemRef> = fixture.movies(library).iter().map(|row| ItemRef::Movie(row.id)).collect();
    fixture.world.interrupt(Provider::Omdb, ProviderError::Unavailable, 6);
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    let problems = fixture.finish(fixture.app.start_scrape(library, items, options, Files::Write));
    assert_eq!(problems, [("OMDb".to_owned(), ErrorCode::Network)]);
    let has_ratings = |row: &MovieRow| !fixture.store().movie(row.id).unwrap().unwrap().metadata.ratings.is_empty();
    assert_eq!(fixture.movies(library).iter().filter(|row| has_ratings(row)).count(), 34);
}

#[test]
fn only_empty_fields_are_filled_from_both_sources() {
    let (fixture, library) = with_two_sources();
    let mut heat = fixture.movie(library, "Heat");
    heat.metadata.plot = Some("Mine".to_owned());
    fixture.store().save_movies(std::slice::from_ref(&heat)).unwrap();
    fixture.world.change_movies(|movies| movies[0].metadata.genres = vec!["Crime".to_owned()]);
    let options = ScrapeOptions { only_empty: true, ..ScrapeOptions::default() };
    assert_eq!(
        fixture.finish(fixture.app.start_scrape(library, vec![ItemRef::Movie(heat.id)], options, Files::Write)),
        []
    );
    let heat = fixture.movie(library, "Heat").metadata;
    assert_eq!((heat.plot.as_deref(), heat.tagline.as_deref()), (Some("Mine"), Some("A tagline")));
    assert_eq!((heat.genres, heat.ids.len()), (vec!["Crime".to_owned()], 3));
}

#[test]
fn a_source_for_texts_gives_only_texts() {
    let (fixture, library) = with_two_sources();
    fixture.world.change_tvdb_movies(|movies| movies[0].metadata.ratings = vec![rating(Provider::Tvdb, 1.0, 10.0)]);
    fixture.change_settings(|scrape| {
        scrape.movie_providers = vec![Provider::Tmdb];
        scrape.text_provider = Some(Provider::Tvdb);
    });
    assert_eq!(scrape(&fixture, library, "Heat"), []);
    let heat = fixture.movie(library, "Heat at TheTVDB");
    assert_eq!(heat.metadata.tagline.as_deref(), Some("A tagline"));
    assert_eq!((heat.metadata.studios.len(), heat.metadata.ratings.len(), heat.metadata.ids.len()), (0, 0, 2));
    let images = wait(fixture.app.artwork_candidates(ItemRef::Movie(heat.id))).unwrap();
    assert!(images.iter().all(|image| image.provider == Provider::Tmdb), "{images:?}");
}

#[test]
fn an_update_asks_a_source_without_ratings_only_for_an_id() {
    let (fixture, library) = with_two_sources();
    fixture.add_key("omdb");
    fixture.world.rate("tt0113277", &[(Provider::Imdb, 8.3, 10.0)]);
    fixture.world.change_movies(|movies| movies[0].metadata.ids.truncate(1));
    let update = |ids: Vec<_>| {
        let mut heat = fixture.movie(library, "Heat");
        (heat.metadata.ids, heat.metadata.ratings) = (ids, Vec::new());
        fixture.store().save_movies(std::slice::from_ref(&heat)).unwrap();
        fixture.world.requests();
        let problems =
            fixture.finish(fixture.app.start_rating_update(library, vec![ItemRef::Movie(heat.id)], Files::Write));
        let asks_tvdb = fixture.world.requests().iter().any(|(source, _)| *source == Provider::Tvdb);
        (problems, asks_tvdb, fixture.movie(library, "Heat").metadata.ratings.len())
    };
    let (main, other) = (id(Provider::Tmdb, "949"), id(Provider::Tvdb, "148"));
    assert_eq!(update(vec![main.clone(), id(Provider::Imdb, "tt0113277")]), (vec![], false, 1));
    assert_eq!(update(vec![main, other.clone()]), (vec![], true, 1), "TheTVDB knows the id at IMDb");

    // Nothing that has ratings answers, so the movie itself can be tried again.
    fixture.change_settings(|scrape| scrape.movie_providers = vec![Provider::Tvdb]);
    fixture.world.break_source(Provider::Omdb, ProviderError::Unavailable);
    let (mut problems, ..) = update(vec![other]);
    problems.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(problems, [("Heat".to_owned(), ErrorCode::Network), ("OMDb".to_owned(), ErrorCode::Network)]);
}

#[test]
fn a_rating_edited_during_an_update_stays() {
    let (fixture, library) = movies_in(&[HEAT]);
    fixture.world.add_movie(heat());
    scrape(&fixture, library, "Heat");
    fixture.world.change_movies(|movies| movies[0].metadata.ratings = vec![rating(Provider::Tmdb, 7.9, 10.0)]);
    let mut heat = fixture.movie(library, "Heat");
    fixture.world.hold_title("949");
    let asked = fixture.world.times_asked("949");
    let job = fixture.app.start_rating_update(library, vec![ItemRef::Movie(heat.id)], Files::Write);
    fixture.world.wait_until_asked("949", asked + 1);
    heat.metadata.ratings = vec![rating(Provider::Tmdb, 2.0, 10.0)];
    fixture.store().save_movies(std::slice::from_ref(&heat)).unwrap();
    fixture.world.let_go();
    assert_eq!(fixture.finish(job), []);
    assert_eq!(fixture.movie(library, "Heat").metadata.ratings, heat.metadata.ratings);
}

#[test]
fn a_rating_of_an_episode_edited_during_an_update_stays() {
    let (fixture, library, item) = series();
    let mut dark = show(id(Provider::Tmdb, "70523"), "Dark", 2017, &[(1, 1, "Secrets"), (1, 2, "Lies")]);
    fixture.world.add_tmdb_show(dark.clone());
    fixture.finish(fixture.app.start_scrape(library, vec![item], ScrapeOptions::default(), Files::Write));
    for episode in &mut dark.episodes {
        episode.metadata.ratings = vec![rating(Provider::Tmdb, 9.0, 10.0)];
    }
    fixture.world.replace_tmdb_show(dark);
    let ItemRef::Show(show) = item else { unreachable!() };
    fixture.world.hold_title("70523");
    let asked = fixture.world.times_asked("70523");
    let job = fixture.app.start_rating_update(library, vec![item], Files::Write);
    fixture.world.wait_until_asked("70523", asked + 1);
    let mut episodes = fixture.store().episodes(show).unwrap();
    episodes[0].metadata.ratings = vec![rating(Provider::Tmdb, 2.0, 10.0)];
    fixture.store().save_episodes(&episodes[..1]).unwrap();
    fixture.world.let_go();
    assert_eq!(fixture.finish(job), []);
    let episodes = fixture.store().episodes(show).unwrap();
    let values: Vec<f32> = episodes[..2].iter().map(|episode| episode.metadata.ratings[0].value).collect();
    assert_eq!(values, [2.0, 9.0]);
}
