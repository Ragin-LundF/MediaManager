//! Scraping and editing of shows.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::world::{id, show};
use common::{Fixture, fixture, wait};
use mm_app::{BulkChange, ScrapeOptions};
use mm_domain::ids::{ItemRef, LibraryId, ShowId};
use mm_domain::library::LibraryKind;
use mm_domain::metadata::Provider;
use mm_domain::rows::EpisodeRow;
use mm_domain::tv::EpisodeNumber;

fn scanned(files: &[&str]) -> (Fixture, LibraryId, ShowId) {
    let fixture = fixture();
    for path in files {
        fixture.write(&format!("Series/{path}"), path);
    }
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let id = wait(fixture.app.shows(Some(library))).unwrap()[0].id;
    (fixture, library, id)
}

fn episode(fixture: &Fixture, show: ShowId, season: u32, episode: u32) -> EpisodeRow {
    let rows = wait(fixture.app.episodes(show)).unwrap();
    rows.into_iter().find(|row| row.number == Some(EpisodeNumber { season, episode })).unwrap()
}

#[test]
fn a_show_is_scraped_without_any_key() {
    let (fixture, library, id_) =
        scanned(&["Dark (2017)/Season 1/Dark.S01E01-E02.mkv", "Dark (2017)/Season 1/Dark.S01E03.mkv"]);
    let episodes = [(0, 1, "Special"), (1, 1, "Secrets"), (1, 2, "Lies"), (1, 3, "Past"), (2, 1, "Beginnings")];
    fixture.world.add_tvmaze_show(show(id(Provider::Tvmaze, "17861"), "Dark", 2017, &episodes));

    let job = fixture.app.start_scrape(library, vec![ItemRef::Show(id_)], ScrapeOptions::default());

    assert_eq!(fixture.finish(job), []);
    let rows = wait(fixture.app.episodes(id_)).unwrap();
    let titles: Vec<_> = rows.iter().map(|row| (row.title.as_str(), row.has_video())).collect();
    assert_eq!(titles, [("Secrets", true), ("Lies", true), ("Past", true), ("Beginnings", false)]);
    let nfo = fixture.read("Series/Dark (2017)/Season 1/Dark.S01E01-E02.nfo");
    assert_eq!(nfo.matches("<episodedetails>").count(), 2, "{nfo}");
    // Season 2 has no file yet, so it needs no poster.
    assert_eq!(
        fixture.files("Series/Dark (2017)"),
        [
            "Season 1/Dark.S01E01-E02-thumb.jpg",
            "Season 1/Dark.S01E01-E02.jpg",
            "Season 1/Dark.S01E01-E02.mkv",
            "Season 1/Dark.S01E01-E02.nfo",
            "Season 1/Dark.S01E03-thumb.jpg",
            "Season 1/Dark.S01E03.jpg",
            "Season 1/Dark.S01E03.mkv",
            "Season 1/Dark.S01E03.nfo",
            "Season 1/Season01.jpg",
            "Season 1/poster.jpg",
            "Season 1/season.nfo",
            "poster.jpg",
            "season01-poster.jpg",
            "tvshow.nfo"
        ]
    );
    let detail = wait(fixture.app.show(id_)).unwrap().unwrap();
    assert_eq!(detail.seasons.iter().map(|season| season.number).collect::<Vec<_>>(), [1, 2]);

    // Nothing is new to a scan or a second scrape.
    let before = wait(fixture.app.episode(rows[0].id)).unwrap().unwrap();
    fixture.scan(library);
    fixture.finish(fixture.app.start_scrape(library, vec![ItemRef::Show(id_)], ScrapeOptions::default()));
    assert_eq!(wait(fixture.app.episode(rows[0].id)).unwrap().unwrap(), before);
    assert_eq!(wait(fixture.app.show(id_)).unwrap().unwrap(), detail);
}

#[test]
fn a_corrected_show_keeps_nothing_of_the_wrong_one() {
    let (fixture, library, id_) = scanned(&["Dark (2017)/Dark.S01E01.mkv", "Dark (2017)/Dark.S01E02.mkv"]);
    let wrong =
        show(id(Provider::Tvmaze, "1"), "Dark", 2017, &[(1, 1, "Wrong one"), (1, 2, "Wrong two"), (1, 3, "Gone")]);
    fixture.world.add_tvmaze_show(wrong);
    fixture.world.add_tvmaze_show(show(id(Provider::Tvmaze, "2"), "Dark Matter", 2015, &[(1, 1, "Right")]));
    fixture.finish(fixture.app.start_scrape(library, vec![ItemRef::Show(id_)], ScrapeOptions::default()));
    let first = ItemRef::Episode(episode(&fixture, id_, 1, 1).id);
    fixture.finish(fixture.app.start_change(library, vec![first], BulkChange::Watched(true)));

    let pick = fixture.app.apply_match(ItemRef::Show(id_), id(Provider::Tvmaze, "2"), ScrapeOptions::default());
    assert_eq!(wait(pick).unwrap(), []);

    let rows = wait(fixture.app.episodes(id_)).unwrap();
    let rows: Vec<_> = rows.iter().map(|row| (row.title.as_str(), row.watched)).collect();
    assert_eq!(rows, [("Right", true), ("", false)]);
}

#[test]
fn watched_and_edits_reach_episodes_and_their_nfos() {
    let (fixture, library, id_) = scanned(&["Dark/Season 1/Dark.S01E01.mkv", "Dark/Season 1/Dark.S01E02.mkv"]);
    fixture.finish(fixture.app.start_change(library, vec![ItemRef::Show(id_)], BulkChange::Watched(true)));
    assert_eq!(wait(fixture.app.shows(Some(library))).unwrap()[0].watched_count, 2);
    assert!(fixture.read("Series/Dark/Season 1/Dark.S01E02.nfo").contains("<watched>true</watched>"));

    let before = wait(fixture.app.episode(episode(&fixture, id_, 1, 1).id)).unwrap().unwrap();
    let mut after = before.clone();
    after.metadata.title = "Secrets".to_owned();
    after.numbers.aired = Some(EpisodeNumber { season: 1, episode: 7 });
    let saved = wait(fixture.app.save_episode(before, after)).unwrap();
    assert_eq!(saved.problems, []);
    assert_eq!(episode(&fixture, id_, 1, 7).title, "Secrets");
    let nfo = fixture.read("Series/Dark/Season 1/Dark.S01E01.nfo");
    assert!(nfo.contains("<episode>7</episode>") && nfo.contains("Secrets"), "{nfo}");

    let detail = wait(fixture.app.show(id_)).unwrap().unwrap();
    let mut season = detail.seasons[0].clone();
    season.metadata.title = "Cycle one".to_owned();
    wait(fixture.app.save_season(detail.seasons[0].clone(), season)).unwrap();
    assert!(fixture.read("Series/Dark/tvshow.nfo").contains("Cycle one"));
}
