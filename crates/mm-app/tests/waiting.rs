//! What happens while a job waits for the network, and when the app ends meanwhile.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::time::Duration;

use common::world::{id, movie};
use common::{Fixture, fixture, movies_in, wait};
use mm_app::{Files, ImageChoice, ScrapeOptions};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, JobId, LibraryId};
use mm_domain::jobs::{ErrorCode, JobState};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockableField;
use mm_domain::metadata::Provider;

/// The images of a scrape of "Heat" wait.
fn waiting() -> (Fixture, LibraryId, ItemRef) {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video")]);
    fixture.world.add_movie(movie("949", "Heat", 1995));
    fixture.world.add_movie(movie("111", "Heat", 1986));
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    fixture.world.hold_downloads(Some("949"));
    fixture.end_of(fixture.app.start_scrape(library, vec![item], ScrapeOptions::default(), Files::Write));
    fixture.world.wait_for_download();
    (fixture, library, item)
}

fn last_job(fixture: &Fixture) -> JobId {
    fixture.app.jobs().last().unwrap().progress.id
}

#[test]
fn a_waiting_download_does_not_replace_the_image_the_user_picked() {
    let (fixture, _, item) = waiting();
    let mine = ImageChoice::Url("https://images.test/mine.jpg".to_owned());
    wait(fixture.app.set_artwork(item, ArtworkKind::Poster, mine, Files::Write)).unwrap();
    fixture.world.hold_downloads(None);
    assert_eq!(fixture.finish(last_job(&fixture)), []);
    assert_eq!(fixture.read("Movies/Heat (1995)/poster.jpg"), "https://images.test/mine.jpg");
    assert_eq!(fixture.read("Movies/Heat (1995)/fanart.jpg"), "https://images.test/949-fanart.jpg");
}

#[test]
fn a_waiting_download_of_the_wrong_film_is_dropped() {
    let (fixture, library, item) = waiting();
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    wait(fixture.app.apply_match(item, id(Provider::Tmdb, "111"), options, Files::Write)).unwrap();
    fixture.world.hold_downloads(None);
    assert_eq!(fixture.finish(last_job(&fixture)), []);
    assert_eq!(fixture.files("Movies/Heat (1995)"), ["Heat.mkv", "Heat.nfo"]);
    assert_eq!(fixture.movie(library, "Heat").metadata.year, Some(1986));
}

#[test]
fn a_short_failure_of_the_connection_is_bridged_and_a_long_one_ends_the_job() {
    let files: Vec<_> = (0..20).map(|number| format!("Film{number:02} (2001)/film.mkv")).collect();
    let fixture = fixture().with_key();
    for (number, file) in files.iter().enumerate() {
        fixture.write(&format!("Movies/{file}"), "video");
        fixture.world.add_movie(movie(&number.to_string(), &format!("Film{number:02}"), 2001));
    }
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    let items: Vec<_> = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };

    fixture.world.go_offline(2);
    let job = fixture.app.start_scrape(library, items[..5].to_vec(), options.clone(), Files::Write);
    assert_eq!((fixture.finish(job), fixture.end_of(job)), (Vec::new(), JobState::Done));

    fixture.world.go_offline(usize::MAX);
    let job = fixture.app.start_scrape(library, items, options, Files::Write);
    let errors = fixture.finish(job);
    assert_eq!(fixture.end_of(job), JobState::Failed);
    assert!(errors.len() < 20 && errors.iter().all(|(_, code)| *code == ErrorCode::Network), "{errors:?}");
}

#[test]
fn ending_the_app_waits_for_the_item_in_work_only() {
    let (fixture, library, item) = waiting();
    let before = fixture.movie(library, "Heat");
    let mut after = before.clone();
    after.metadata.plot = Some("Mine".to_owned());
    let save = fixture.app.save_movie(before, after, Files::Write);
    let write = fixture.app.start_nfo_write(library, vec![item], false, Files::Write);

    assert!(fixture.app.finish(Duration::from_secs(20)));

    wait(save).unwrap();
    assert!(fixture.read("Movies/Heat (1995)/Heat.nfo").contains("Mine"));
    assert!(fixture.app.jobs().iter().all(|job| !matches!(job.progress.state, JobState::Queued | JobState::Running)));
    assert_ne!(fixture.end_of(write), JobState::Failed);
    let late = fixture.app.start_scan(library);
    assert_eq!(fixture.end_of(late), JobState::Cancelled);
}

#[test]
fn another_try_keeps_the_options_of_the_first_one() {
    let nfo = "<movie><title>Heat</title><year>1995</year><plot>Imported</plot></movie>";
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video"), ("Heat (1995)/Heat.nfo", nfo)]);
    let mut found = movie("949", "Heat", 1995);
    (found.metadata.tagline, found.metadata.runtime_minutes) = (Some("Theirs".to_owned()), Some(170));
    fixture.world.add_movie(found);
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    fixture.world.go_offline(3);
    let skipped = [LockableField::Tagline].into();
    let options = ScrapeOptions { skipped, only_empty: true, artwork: false, title: None };
    let job = fixture.app.start_scrape(library, vec![item], options, Files::Write);
    assert_eq!(fixture.finish(job), [("Heat".to_owned(), ErrorCode::Network)]);

    assert_eq!(fixture.finish(fixture.app.retry_job(job, Files::Write).unwrap()), []);

    let metadata = fixture.movie(library, "Heat").metadata;
    assert_eq!(
        (metadata.plot.as_deref(), metadata.tagline, metadata.runtime_minutes),
        (Some("Imported"), None, Some(170))
    );
    assert_eq!(fixture.world.downloads().len(), 0);
}

#[test]
fn another_try_for_artwork_gets_the_same_kinds() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video"), ("Up (2009)/Up.mkv", "other")]);
    fixture.world.add_movie(movie("949", "Heat", 1995));
    let items: Vec<_> = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    let job = fixture.app.start_artwork(library, items, Some(vec![ArtworkKind::Fanart]));
    assert_eq!(fixture.finish(job).len(), 2);
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    fixture.finish(fixture.app.start_scrape(library, vec![item], options, Files::Write));

    assert_eq!(fixture.finish(fixture.app.retry_job(job, Files::Write).unwrap()).len(), 1);

    let files = fixture.files("Movies/Heat (1995)");
    assert!(files.contains(&"fanart.jpg".to_owned()) && !files.contains(&"poster.jpg".to_owned()), "{files:?}");
}
