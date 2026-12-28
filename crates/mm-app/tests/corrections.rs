//! What the user tells the app when it guessed wrong.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::world::{id, movie, show};
use common::{Fixture, fixture, movies_in, scrape, wait};
use mm_app::{Error, Files, ScrapeOptions};
use mm_domain::ids::{ItemRef, LibraryId, ShowId};
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockableField;
use mm_domain::metadata::Provider;
use mm_domain::rows::{AttentionFlag, EpisodeRow};
use mm_domain::tv::EpisodeNumber;
use time::macros::date;

/// A scraped show with these files and the episodes 1x01 to 1x03 at the provider, all aired.
fn series(files: &[&str]) -> (Fixture, LibraryId, ShowId) {
    let fixture = fixture();
    for file in files {
        fixture.write(&format!("Series/Dark (2017)/{file}"), file);
    }
    let mut dark = show(id(Provider::Tvmaze, "1"), "Dark", 2017, &[(1, 1, "Secrets"), (1, 2, "Lies"), (1, 3, "Past")]);
    for (episode, number) in dark.episodes.iter_mut().zip(["11", "12", "13"]) {
        episode.metadata.ids = vec![id(Provider::Tvmaze, number)];
        episode.metadata.first_aired = Some(date!(2017 - 12 - 01));
    }
    fixture.world.add_tvmaze_show(dark);
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let show = wait(fixture.app.shows(Some(library))).unwrap()[0].id;
    let job = fixture.app.start_scrape(library, vec![ItemRef::Show(show)], ScrapeOptions::default(), Files::Write);
    assert_eq!(fixture.finish(job), []);
    (fixture, library, show)
}

fn rows(fixture: &Fixture, show: ShowId) -> Vec<EpisodeRow> {
    wait(fixture.app.episodes(show)).unwrap()
}

fn row(fixture: &Fixture, show: ShowId, episode: u32) -> EpisodeRow {
    rows(fixture, show).into_iter().find(|row| row.number == Some(EpisodeNumber { season: 1, episode })).unwrap()
}

#[test]
fn a_hidden_file_needs_nothing_and_stays_hidden_after_a_scan() {
    let (fixture, library) = movies_in(&[("Holiday 2009/clip.mkv", "video")]);
    let movie = || fixture.movies(library).remove(0);
    assert_ne!(movie().attention, []);
    let item = ItemRef::Movie(movie().id);
    wait(fixture.app.set_hidden(vec![item], true)).unwrap();
    fixture.write("Movies/Holiday 2009/clip.nfo", "<movie><title>Beach</title></movie>");
    fixture.scan(library);
    assert_eq!((movie().title.as_str(), movie().hidden, movie().attention.len()), ("Beach", true, 0));

    wait(fixture.app.set_hidden(vec![item], false)).unwrap();
    assert!(movie().attention.contains(&AttentionFlag::Unidentified));
}

#[test]
fn an_undone_match_leaves_no_trace_but_the_images() {
    let (fixture, library) = movies_in(&[
        ("Heat (1995)/Heat (1995).mkv", "video"),
        ("Heat (1995)/Heat (1995).nfo", "<movie><title>Heat</title><plot>Mine.</plot></movie>"),
    ]);
    fixture.world.add_movie(movie("949", "Heat", 1995));
    fixture.world.add_movie(movie("950", "Heat", 1995));
    assert_eq!(scrape(&fixture, library, "Heat"), [("Heat".to_owned(), ErrorCode::NoMatch)]);
    let before = fixture.movie(library, "Heat");
    let item = ItemRef::Movie(before.id);
    assert!(matches!(wait(fixture.app.undo_match(item, Files::Write)), Err(Error::NotFound)));

    let wrong = id(Provider::Tmdb, "950");
    assert_eq!(wait(fixture.app.apply_match(item, wrong, ScrapeOptions::default(), Files::Write)).unwrap(), []);
    assert!(!fixture.movies(library)[0].attention.contains(&AttentionFlag::NeedsReview));
    assert_eq!(wait(fixture.app.undo_match(item, Files::Write)).unwrap(), []);

    let after = fixture.movie(library, "Heat");
    assert_eq!((&after.metadata, &after.locked), (&before.metadata, &before.locked));
    assert!(fixture.movies(library)[0].attention.contains(&AttentionFlag::NeedsReview));
    let nfo = fixture.read("Movies/Heat (1995)/Heat (1995).nfo");
    assert!(nfo.contains("Mine.") && !nfo.contains("950"), "{nfo}");
    assert!(matches!(wait(fixture.app.undo_match(item, Files::Write)), Err(Error::NotFound)), "only once");
}

#[test]
fn an_undone_match_of_a_show_brings_its_episodes_back() {
    let (fixture, _, id_) = series(&["Dark.S01E01.mkv"]);
    let item = ItemRef::Show(id_);
    let state = || {
        let detail = wait(fixture.app.show(id_)).unwrap().unwrap();
        let seasons: Vec<_> = detail.seasons.into_iter().map(|season| (season.number, season.metadata)).collect();
        let episodes: Vec<_> =
            rows(&fixture, id_).into_iter().map(|row| (row.number, row.title.clone(), row.has_video())).collect();
        (detail.show.metadata, seasons, episodes)
    };
    let before = state();
    let other = show(id(Provider::Tvmaze, "2"), "Dark Matter", 2015, &[(1, 1, "Wrong"), (2, 1, "Wrong too")]);
    fixture.world.add_tvmaze_show(other);
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    wait(fixture.app.apply_match(item, id(Provider::Tvmaze, "2"), options, Files::Write)).unwrap();
    assert_ne!(state(), before);
    wait(fixture.app.undo_match(item, Files::Write)).unwrap();
    assert_eq!(state(), before);
}

#[test]
fn a_match_can_leave_alone_what_is_there() {
    let (fixture, library) = movies_in(&[
        ("Heat (1995)/Heat (1995).mkv", "video"),
        (
            "Heat (1995)/Heat (1995).nfo",
            "<movie><title>Heat</title><year>1995</year><plot>Mine.</plot>
             <uniqueid type=\"imdb\">tt0113277</uniqueid></movie>",
        ),
    ]);
    let mut heat = movie("949", "Heat", 1995);
    heat.metadata.ids.push(id(Provider::Imdb, "tt0113277"));
    heat.metadata.tagline = Some("A Los Angeles crime saga".to_owned());
    heat.metadata.genres = vec!["Crime".to_owned()];
    fixture.world.add_movie(heat);
    let mut stored = fixture.movie(library, "Heat");
    stored.locked.fields.insert(LockableField::Genres);
    fixture.store().save_movies(&[stored.clone()]).unwrap();

    let options = ScrapeOptions { only_empty: true, ..ScrapeOptions::default() };
    assert_eq!(
        fixture.finish(fixture.app.start_scrape(library, vec![ItemRef::Movie(stored.id)], options, Files::Write)),
        []
    );
    let data = fixture.movie(library, "Heat").metadata;
    assert_eq!((data.plot.as_deref(), data.tagline.is_some()), (Some("Mine."), true));
    assert_eq!(data.genres.len(), 0, "locked");
    assert_eq!(data.ids.len(), 2, "the id of the provider joins");
}

#[test]
fn an_episode_nobody_wants_is_not_missing() {
    let (fixture, library, show) = series(&["Dark.S01E01.mkv"]);
    let missing = || wait(fixture.app.shows(Some(library))).unwrap()[0].missing_count;
    assert_eq!(missing(), 2);
    wait(fixture.app.set_not_collecting(vec![row(&fixture, show, 2).id], true)).unwrap();
    fixture.finish(fixture.app.start_scrape(
        library,
        vec![ItemRef::Show(show)],
        ScrapeOptions::default(),
        Files::Write,
    ));
    assert_eq!(missing(), 1, "a refresh keeps the mark");
    assert!(row(&fixture, show, 2).not_collecting);
    wait(fixture.app.set_not_collecting(vec![row(&fixture, show, 2).id], false)).unwrap();
    assert_eq!(missing(), 2);
}

#[test]
fn a_file_fills_the_hole_it_belongs_to_for_good() {
    let (fixture, library, show) = series(&["Dark.S01E01.mkv", "Making of.mkv"]);
    let unknown = rows(&fixture, show).into_iter().find(|row| row.number.is_none()).unwrap();
    let hole = row(&fixture, show, 3);
    assert_eq!(wait(fixture.app.assign_episode(hole.id, unknown.id, Files::Write)).unwrap(), []);
    fixture.scan(library);
    let found = row(&fixture, show, 3);
    assert_eq!((found.id, found.title.as_str(), found.video), (hole.id, "Past", unknown.video));
    assert_eq!(rows(&fixture, show).len(), 3, "the file without a number is gone from the list");
    assert!(fixture.read("Series/Dark (2017)/Making of.nfo").contains("<episode>3</episode>"));

    // A wrong number: the first episode is missing now.
    let (first, second) = (row(&fixture, show, 1), row(&fixture, show, 2));
    wait(fixture.app.assign_episode(second.id, first.id, Files::Write)).unwrap();
    fixture.scan(library);
    assert_eq!((row(&fixture, show, 1).has_video(), row(&fixture, show, 2).video), (false, first.video));
    assert_eq!(row(&fixture, show, 1).title, "Secrets");
    let taken = fixture.app.assign_episode(found.id, second.id, Files::Write);
    assert!(matches!(wait(taken), Err(Error::NotFound)), "it has a file already");
    assert_eq!(wait(fixture.app.show_of(ItemRef::Episode(first.id))).unwrap(), Some(show));
}

#[test]
fn an_ended_job_leaves_the_list() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat (1995).mkv", "video")]);
    let job = fixture.app.start_scrape(
        library,
        vec![ItemRef::Movie(fixture.movies(library)[0].id)],
        ScrapeOptions::default(),
        Files::Write,
    );
    assert_eq!(fixture.finish(job).len(), 1);
    fixture.app.dismiss_job(job);
    assert!(fixture.app.jobs().iter().all(|known| known.progress.id != job));
    assert_eq!(fixture.app.job_errors(job), []);
}
