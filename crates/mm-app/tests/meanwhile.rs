//! What the user does while the metadata of an item is still on its way.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::world::{id, in_set, movie, picture, show};
use common::{fixture, movies_in, scrape, wait};
use mm_app::{Files, ScrapeOptions};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::ItemRef;
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_domain::metadata::Provider;
use mm_domain::movies::MovieSet;
use mm_domain::rows::AttentionFlag;
use mm_domain::scraped::ScrapedMovieSet;

#[test]
fn a_picked_movie_wins_over_a_running_job() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video")]);
    fixture.world.add_movie(movie("949", "Heat", 1995));
    fixture.world.add_movie(movie("111", "Heat Wave", 1986));
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    fixture.world.hold_title("949");
    let job = fixture.app.start_scrape(library, vec![item], ScrapeOptions::default(), Files::Write);
    fixture.world.wait_for_title("949");

    wait(fixture.app.apply_match(item, id(Provider::Tmdb, "111"), ScrapeOptions::default(), Files::Write)).unwrap();
    fixture.world.let_go();

    assert_eq!(fixture.finish(job), [("Heat".to_owned(), ErrorCode::ChangedMeanwhile)]);
    let movie = fixture.movie(library, "Heat Wave");
    assert_eq!(movie.metadata.ids, [id(Provider::Tmdb, "111")]);
}

#[test]
fn a_picked_movie_keeps_nothing_of_what_a_job_wrote_meanwhile() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video")]);
    let mut wrong = movie("949", "Heat", 1995);
    wrong.metadata.plot = Some("Of the wrong movie".to_owned());
    fixture.world.add_movie(wrong);
    fixture.world.add_movie(movie("111", "Heat Wave", 1986));
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    fixture.world.hold_title("111");
    let pick = fixture.app.apply_match(item, id(Provider::Tmdb, "111"), ScrapeOptions::default(), Files::Write);
    fixture.world.wait_for_title("111");

    scrape(&fixture, library, "Heat");
    assert_eq!(fixture.movie(library, "Heat").metadata.ids, [id(Provider::Tmdb, "949")]);
    fixture.world.let_go();
    wait(pick).unwrap();

    let metadata = fixture.movie(library, "Heat Wave").metadata;
    assert_eq!((metadata.ids, metadata.year), (vec![id(Provider::Tmdb, "111")], Some(1986)));
    assert_ne!(metadata.plot.as_deref(), Some("Of the wrong movie"));
}

#[test]
fn a_picked_show_keeps_nothing_of_what_a_job_wrote_meanwhile() {
    let fixture = fixture();
    fixture.write("Series/Dark (2017)/Dark.S01E01.mkv", "one");
    fixture.write("Series/Dark (2017)/Dark.S01E02.mkv", "two!");
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let wrong = show(id(Provider::Tvmaze, "1"), "Dark", 2017, &[(1, 1, "Secrets"), (1, 2, "Lies")]);
    fixture.world.add_tvmaze_show(wrong);
    fixture.world.add_tvmaze_show(show(id(Provider::Tvmaze, "2"), "Dark Matter", 2015, &[(1, 1, "Pilot")]));
    let show = wait(fixture.app.shows(Some(library))).unwrap()[0].id;
    fixture.world.hold_title("2");
    let pick =
        fixture.app.apply_match(ItemRef::Show(show), id(Provider::Tvmaze, "2"), ScrapeOptions::default(), Files::Write);
    fixture.world.wait_for_title("2");

    fixture.finish(fixture.app.start_scrape(
        library,
        vec![ItemRef::Show(show)],
        ScrapeOptions::default(),
        Files::Write,
    ));
    assert_eq!(wait(fixture.app.episodes(show)).unwrap()[0].title, "Secrets");
    fixture.world.let_go();
    wait(pick).unwrap();

    assert_eq!(wait(fixture.app.shows(Some(library))).unwrap()[0].title, "Dark Matter");
    let episodes = wait(fixture.app.episodes(show)).unwrap();
    assert_eq!(episodes.iter().map(|episode| episode.title.as_str()).collect::<Vec<_>>(), ["Pilot", ""]);
}

#[test]
fn a_late_question_does_not_mark_a_picked_movie() {
    let (fixture, library) = movies_in(&[("Heat/Heat.mkv", "video")]);
    fixture.world.add_movie(movie("949", "Heat", 1995));
    fixture.world.add_movie(movie("111", "Heat", 1986));
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    fixture.world.hold_title("Heat");
    let job = fixture.app.start_scrape(library, vec![item], ScrapeOptions::default(), Files::Write);
    fixture.world.wait_for_title("Heat");

    wait(fixture.app.apply_match(item, id(Provider::Tmdb, "111"), ScrapeOptions::default(), Files::Write)).unwrap();
    fixture.world.let_go();

    fixture.finish(job);
    assert!(!fixture.movies(library)[0].attention.contains(&AttentionFlag::NeedsReview));
}

#[test]
fn edits_of_a_movie_survive_a_job_and_a_pick() {
    for is_pick in [false, true] {
        let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video")]);
        let mut found = movie("949", "Heat", 1995);
        found.metadata.tagline = Some("Theirs".to_owned());
        fixture.world.add_movie(found);
        let before = fixture.movie(library, "Heat");
        let item = ItemRef::Movie(before.id);
        fixture.world.hold_title("949");
        let options = ScrapeOptions::default();
        let (mut job, mut pick) = (None, None);
        if is_pick {
            pick = Some(fixture.app.apply_match(item, id(Provider::Tmdb, "949"), options, Files::Write));
        } else {
            job = Some(fixture.app.start_scrape(library, vec![item], options, Files::Write));
        }
        fixture.world.wait_for_title("949");

        let mut after = before.clone();
        after.metadata.plot = Some("Mine".to_owned());
        wait(fixture.app.save_movie(before, after, Files::Write)).unwrap();
        fixture.world.let_go();
        pick.map(|pick| wait(pick).unwrap());
        job.map(|job| fixture.finish(job));

        let metadata = fixture.movie(library, "Heat").metadata;
        assert_eq!((metadata.plot.as_deref(), metadata.tagline.as_deref()), (Some("Mine"), Some("Theirs")));
    }
}

#[test]
fn a_picked_show_wins_and_edits_of_episodes_survive() {
    for is_corrected in [true, false] {
        let fixture = fixture();
        fixture.write("Series/Dark (2017)/Dark.S01E01.mkv", "one");
        fixture.write("Series/Dark (2017)/Dark.S01E02.mkv", "two!");
        let library = fixture.add_library("Series", LibraryKind::Tv);
        fixture.scan(library);
        let one = show(id(Provider::Tvmaze, "1"), "Dark", 2017, &[(1, 1, "Secrets"), (1, 2, "Lies")]);
        fixture.world.add_tvmaze_show(one);
        fixture.world.add_tvmaze_show(show(id(Provider::Tvmaze, "2"), "Dark Matter", 2015, &[(1, 1, "Pilot")]));
        let show = wait(fixture.app.shows(Some(library))).unwrap()[0].id;
        fixture.world.hold_title("1");
        let job = fixture.app.start_scrape(library, vec![ItemRef::Show(show)], ScrapeOptions::default(), Files::Write);
        fixture.world.wait_for_title("1");

        if is_corrected {
            let pick = fixture.app.apply_match(
                ItemRef::Show(show),
                id(Provider::Tvmaze, "2"),
                ScrapeOptions::default(),
                Files::Write,
            );
            wait(pick).unwrap();
        } else {
            let row = wait(fixture.app.episodes(show)).unwrap()[0].id;
            let before = wait(fixture.app.episode(row)).unwrap().unwrap();
            let mut after = before.clone();
            after.metadata.title = "Mine".to_owned();
            wait(fixture.app.save_episode(before, after, Files::Write)).unwrap();
        }
        fixture.world.let_go();
        fixture.finish(job);

        let title = wait(fixture.app.shows(Some(library))).unwrap()[0].title.clone();
        let episodes = wait(fixture.app.episodes(show)).unwrap();
        let episodes: Vec<_> = episodes.iter().map(|episode| episode.title.as_str()).collect();
        if is_corrected {
            assert_eq!((title.as_str(), episodes), ("Dark Matter", vec!["Pilot", ""]));
        } else {
            assert_eq!((title.as_str(), episodes), ("Dark", vec!["Mine", "Lies"]));
        }
    }
}

#[test]
fn edits_of_a_set_survive() {
    let (fixture, library) = movies_in(&[("Alien (1979)/a.mkv", "a")]);
    fixture.world.add_movie(in_set(movie("348", "Alien", 1979), "8091", "Alien Collection"));
    scrape(&fixture, library, "Alien");
    fixture.world.add_set(ScrapedMovieSet {
        name: "Alien Collection".to_owned(),
        plot: Some("In space.".to_owned()),
        ids: vec![id(Provider::Tmdb, "8091")],
        artwork: vec![picture(ArtworkKind::Poster, "https://images.test/set.jpg")],
        movies: Vec::new(),
    });
    let before = wait(fixture.app.movie_sets()).unwrap().remove(0);
    fixture.world.hold_title("8091");
    let job =
        fixture.app.start_scrape(library, vec![ItemRef::MovieSet(before.id)], ScrapeOptions::default(), Files::Write);
    fixture.world.wait_for_title("8091");

    let after = MovieSet { name: "Mine".to_owned(), plot: Some("Mine too".to_owned()), ..before.clone() };
    wait(fixture.app.save_movie_set(before, after, Files::Write)).unwrap();
    fixture.world.let_go();
    fixture.finish(job);

    let set = wait(fixture.app.movie_sets()).unwrap().remove(0);
    assert_eq!((set.name.as_str(), set.plot.as_deref()), ("Mine", Some("Mine too")));
}

#[test]
fn undoing_a_match_keeps_later_edits() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video")]);
    fixture.world.add_movie(movie("949", "Heat", 1995));
    fixture.world.add_movie(movie("111", "Heat Wave", 1986));
    scrape(&fixture, library, "Heat");
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    wait(fixture.app.apply_match(item, id(Provider::Tmdb, "111"), ScrapeOptions::default(), Files::Write)).unwrap();
    let before = fixture.movie(library, "Heat Wave");
    let mut after = before.clone();
    after.metadata.tagline = Some("Mine".to_owned());
    after.locked.fields.insert(mm_domain::locks::LockableField::Tagline);
    wait(fixture.app.save_movie(before, after, Files::Write)).unwrap();

    wait(fixture.app.undo_match(item, Files::Write)).unwrap();

    let movie = fixture.movie(library, "Heat");
    assert_eq!((movie.metadata.year, movie.metadata.tagline.as_deref()), (Some(1995), Some("Mine")));
    assert_eq!(movie.metadata.ids, [id(Provider::Tmdb, "949")]);
    assert_eq!(movie.locked.fields.len(), 1);
}

#[test]
fn undoing_the_match_of_a_show_keeps_later_edits_of_its_episodes() {
    let fixture = fixture();
    fixture.write("Series/Dark (2017)/Dark.S01E01.mkv", "one");
    fixture.write("Series/Dark (2017)/Dark.S01E02.mkv", "two!");
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let one = show(id(Provider::Tvmaze, "1"), "Dark", 2017, &[(1, 1, "Secrets"), (1, 2, "Lies")]);
    fixture.world.add_tvmaze_show(one);
    let show = ItemRef::Show(wait(fixture.app.shows(Some(library))).unwrap()[0].id);
    wait(fixture.app.apply_match(show, id(Provider::Tvmaze, "1"), ScrapeOptions::default(), Files::Write)).unwrap();
    let ItemRef::Show(show_id) = show else { panic!() };
    let row = wait(fixture.app.episodes(show_id)).unwrap()[0].id;
    let before = wait(fixture.app.episode(row)).unwrap().unwrap();
    let mut after = before.clone();
    after.metadata.plot = Some("Mine".to_owned());
    wait(fixture.app.save_episode(before, after, Files::Write)).unwrap();

    wait(fixture.app.undo_match(show, Files::Write)).unwrap();

    let episode = wait(fixture.app.episode(row)).unwrap().unwrap();
    assert_eq!((episode.metadata.title.as_str(), episode.metadata.plot.as_deref()), ("", Some("Mine")));
}
