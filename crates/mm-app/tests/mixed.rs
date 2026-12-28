//! Libraries with movies and series.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::world::{id, movie, show};
use common::{Fixture, fixture, wait};
use mm_app::{BulkChange, Files, ScrapeOptions};
use mm_domain::ids::{ItemRef, LibraryId, ShowId};
use mm_domain::jobs::{ErrorCode, JobState};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockableField;
use mm_domain::metadata::Provider;
use mm_domain::rows::ShowRow;

const FILES: [&str; 5] = [
    "Drama/Heat (1995).mkv",
    "Apollo 13 (1995)/Apollo 13.mkv",
    "Series/Dark (2017)/Staffel 01 [1080p]/Dark - S01E01.mkv",
    "Series/Dark (2017)/Staffel 01 [1080p]/Dark - S01E02.mkv",
    "Fargo S01E01.mkv",
];

fn scanned(kind: LibraryKind, files: &[&str]) -> (Fixture, LibraryId) {
    let fixture = fixture().with_key();
    for path in files {
        fixture.write(&format!("Media/{path}"), path);
    }
    let library = fixture.add_library("Media", kind);
    assert_eq!(fixture.scan(library), (JobState::Done, vec![]));
    (fixture, library)
}

fn shows(fixture: &Fixture, library: LibraryId) -> Vec<ShowRow> {
    wait(fixture.app.shows(Some(library))).unwrap()
}

fn episode_count(fixture: &Fixture, show: ShowId) -> usize {
    wait(fixture.app.episodes(show)).unwrap().len()
}

fn everything(fixture: &Fixture, library: LibraryId) -> Vec<ItemRef> {
    let movies = fixture.movies(library).into_iter().map(|movie| ItemRef::Movie(movie.id));
    movies.chain(shows(fixture, library).into_iter().map(|show| ItemRef::Show(show.id))).collect()
}

fn becomes_mixed(fixture: &Fixture, library: LibraryId) {
    let mut stored = wait(fixture.app.libraries()).unwrap().remove(0);
    stored.kind = LibraryKind::Mixed;
    assert_eq!(wait(fixture.app.save_library(stored)).unwrap(), library);
    assert_eq!(fixture.scan(library), (JobState::Done, vec![]));
}

fn watch(fixture: &Fixture, library: LibraryId, item: ItemRef) {
    let job = fixture.app.start_change(library, vec![item], vec![BulkChange::Watched(true)], Files::AppOnly);
    assert_eq!(fixture.finish(job), []);
}

#[test]
fn both_kinds_live_in_one_library() {
    let (fixture, library) = scanned(LibraryKind::Mixed, &FILES);
    assert_eq!(fixture.titles(library), ["Apollo 13", "Heat"]);
    let series = shows(&fixture, library);
    assert_eq!(series.iter().map(|show| show.title.as_str()).collect::<Vec<_>>(), ["Dark"]);
    assert_eq!(episode_count(&fixture, series[0].id), 2);
    let unassigned = wait(fixture.app.unassigned_videos(library)).unwrap();
    assert_eq!(unassigned, [fixture.path("Media/Fargo S01E01.mkv")]);

    let before = everything(&fixture, library);
    fixture.scan(library);
    assert_eq!(everything(&fixture, library), before);
}

/// Everything the app knows about the titles, without a word on their order.
fn state(fixture: &Fixture, library: LibraryId) -> Vec<String> {
    let store = fixture.store();
    let mut state: Vec<String> = Vec::new();
    for item in everything(fixture, library) {
        match item {
            ItemRef::Movie(id) => state.push(format!("{:?}", store.movie(id).unwrap())),
            ItemRef::Show(id) => {
                let (show, seasons) = (store.show(id).unwrap(), store.seasons(id).unwrap());
                state.push(format!("{show:?} {seasons:?} {:?}", store.episodes(id).unwrap()));
            }
            _ => {}
        }
    }
    state
}

#[test]
fn a_movie_library_becomes_mixed_and_changes_no_title() {
    let (fixture, library) = scanned(LibraryKind::Movies, &FILES[..4]);
    fixture.world.add_movie(movie("949", "Heat", 1995));
    assert_eq!(common::scrape(&fixture, library, "Heat"), []);
    watch(&fixture, library, ItemRef::Movie(fixture.movie(library, "Heat").id));
    // An edit without a lock.
    fixture.change_all_settings(|settings| settings.lock_edited_fields = false);
    let dark = fixture.movies(library).into_iter().find(|movie| movie.title.starts_with("Dark")).unwrap().id;
    let tag = BulkChange::Add(mm_app::WordList::Tags, vec!["mine".to_owned()]);
    let job = fixture.app.start_change(library, vec![ItemRef::Movie(dark)], vec![tag], Files::AppOnly);
    assert_eq!(fixture.finish(job), []);
    let (before, files) = (state(&fixture, library), fixture.files("Media"));

    becomes_mixed(&fixture, library);

    assert_eq!((state(&fixture, library), fixture.files("Media")), (before, files));
    assert_eq!(shows(&fixture, library), []);
}

#[test]
fn a_scan_that_is_cut_off_loses_no_title() {
    let names: Vec<String> = (1..=250).map(|number| format!("Show {number:03}/Show S01E01.mkv")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (fixture, library) = scanned(LibraryKind::Movies, &names);
    let before = everything(&fixture, library);
    let mut stored = wait(fixture.app.libraries()).unwrap().remove(0);
    stored.kind = LibraryKind::Mixed;
    wait(fixture.app.save_library(stored)).unwrap();
    // Every folder is grouped again.
    for name in &names {
        fixture.write(&format!("Media/{}/poster.jpg", name.split('/').next().unwrap()), "p");
    }
    for _ in 0..5 {
        let job = fixture.app.start_scan(library);
        std::thread::sleep(std::time::Duration::from_millis(20));
        fixture.app.cancel_job(job);
        fixture.end_of(job);
        assert_eq!(everything(&fixture, library), before);
    }
    assert_eq!(fixture.scan(library), (JobState::Done, vec![]));
    assert_eq!(everything(&fixture, library), before);
}

#[test]
fn a_title_whose_folder_was_away_or_got_another_name_stays_what_it_is() {
    let files = ["Band (2001)/Part 1.mkv", "Heat (1995)/Heat.mkv"];
    let (fixture, library) = scanned(LibraryKind::Tv, &files);
    becomes_mixed(&fixture, library);
    let before = everything(&fixture, library);
    assert_eq!(before.len(), 2);
    let rename = |from: &str, to: &str| std::fs::rename(fixture.path(from), fixture.path(to)).unwrap();
    rename("Media/Band (2001)", "away");
    fixture.scan(library);
    rename("away", "Media/Band (2001)");
    fixture.scan(library);
    assert_eq!(everything(&fixture, library), before);
    rename("Media/Band (2001)", "Media/Band");
    fixture.scan(library);
    assert_eq!(everything(&fixture, library), before);
    assert_eq!(fixture.titles(library), [] as [&str; 0]);
}

#[test]
fn the_user_corrects_what_a_folder_is() {
    let files = [
        "TV/Band (2001)/Staffel 1/Part 1.mkv",
        "TV/Band (2001)/Staffel 1/Part 2.mkv",
        "TV/Mini (2002)/One.mkv",
        "TV/Mini (2002)/Two.mkv",
        "Film (2003)/Film 1x01.mkv",
        "loose.mkv",
    ];
    let (fixture, library) = scanned(LibraryKind::Mixed, &files);
    let names = || {
        let mut names: Vec<String> = shows(&fixture, library).into_iter().map(|show| show.title).collect();
        names.sort();
        names
    };
    assert_eq!((names(), fixture.titles(library).len()), (vec!["Band".to_owned(), "Film".to_owned()], 3));
    let one = ItemRef::Movie(fixture.movie(library, "One").id);
    let film = shows(&fixture, library).into_iter().find(|show| show.title == "Film").unwrap();
    let film = ItemRef::Show(film.id);
    let loose = ItemRef::Movie(fixture.movie(library, "loose").id);
    watch(&fixture, library, loose);
    let (on_disk, untouched) = (fixture.files("Media"), fixture.movie(library, "loose"));

    let preview = |item| wait(fixture.app.preview_kind_change(library, vec![item])).unwrap();
    assert_eq!(preview(one), mm_app::KindChange { folders: vec!["TV/Mini (2002)".into()], titles: 2 });
    assert_eq!(preview(film), mm_app::KindChange { folders: vec!["Film (2003)".into()], titles: 1 });
    assert_eq!(preview(loose), mm_app::KindChange::default());

    for item in [one, film, loose] {
        assert_eq!(fixture.finish(fixture.app.start_kind_change(library, vec![item])), []);
        assert_eq!(fixture.scan(library), (JobState::Done, vec![]));
    }
    assert_eq!(
        (names(), fixture.titles(library)),
        (vec!["Band".to_owned(), "Mini".to_owned()], vec!["Film".to_owned(), "loose".to_owned()])
    );
    assert_eq!((fixture.files("Media"), fixture.movie(library, "loose")), (on_disk, untouched));

    // And back.
    let film = ItemRef::Movie(fixture.movies(library)[0].id);
    fixture.finish(fixture.app.start_kind_change(library, vec![film]));
    fixture.scan(library);
    assert_eq!(names(), ["Band", "Film", "Mini"]);
}

#[test]
fn a_title_whose_folder_is_away_does_not_change_its_kind() {
    let (fixture, library) = scanned(LibraryKind::Mixed, &["Heat (1995)/Heat.mkv", "Up (2009)/Up.mkv"]);
    let heat = ItemRef::Movie(fixture.movie(library, "Heat").id);
    std::fs::rename(fixture.path("Media/Heat (1995)"), fixture.path("away")).unwrap();
    let errors = fixture.finish(fixture.app.start_kind_change(library, vec![heat]));
    assert_eq!(errors, [("Heat (1995)".to_owned(), ErrorCode::NotFound)]);
    assert_eq!(fixture.titles(library), ["Heat", "Up"]);
}

#[test]
fn a_renamed_movie_stays_beside_its_neighbours() {
    let files = ["movie/Comedy/Clerks (1994).mkv", "movie/Comedy/Mallrats (1995).mkv", "movie/A/Alien (1979)/a.mkv"];
    let rename = |folder: &str| {
        let (fixture, library) = scanned(LibraryKind::Mixed, &files);
        fixture.change_profile(|profile| {
            folder.clone_into(&mut profile.templates.movie_folder);
            "${title}".clone_into(&mut profile.templates.movie_file);
        });
        let items = everything(&fixture, library);
        let plan = wait(fixture.app.preview_rename(library, items.clone())).unwrap();
        assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
        let renamed = fixture.files("Media");
        for _ in 0..2 {
            let again = wait(fixture.app.preview_rename(library, items.clone())).unwrap();
            assert_eq!(again.items, [], "{folder}");
            assert_eq!(fixture.scan(library), (JobState::Done, vec![]));
            assert_eq!(everything(&fixture, library), items);
        }
        renamed
    };
    let beside = ["movie/A/Alien - 1979/Alien.mkv", "movie/Comedy/Clerks - 1994/Clerks.mkv"];
    assert_eq!(rename("${title} - ${year}")[..2], beside);
    assert_eq!(rename("${title[0]}/${title}")[..2], ["A/Alien/Alien.mkv", "C/Clerks/Clerks.mkv"]);
    // Movies that share the folder do not get one in the other.
    let same_name = ["movie/A/Comedy/Alien.mkv", "movie/Comedy/Clerks.mkv", "movie/Comedy/Mallrats.mkv"];
    assert_eq!(rename("Comedy"), same_name);
    assert_eq!(rename("")[..2], ["movie/A/Alien (1979)/Alien.mkv", "movie/Comedy/Clerks.mkv"]);
}

#[test]
fn a_tv_library_becomes_mixed_and_keeps_what_was_done() {
    // Nothing but the library says that the second one is a show.
    let files = ["Dark/Season 1/Dark S01E01.mkv", "Mini/1.mkv", "Mini/2.mkv", "Heat (1995)/Heat.mkv"];
    let (fixture, library) = scanned(LibraryKind::Tv, &files);
    let of = |title: &str| shows(&fixture, library).into_iter().find(|show| show.title == title).unwrap();
    let mini = of("Mini");
    let mut detail = wait(fixture.app.show(mini.id)).unwrap().unwrap().show;
    let before = detail.clone();
    detail.metadata.plot = Some("Mine".to_owned());
    detail.locked.fields.insert(LockableField::Plot);
    wait(fixture.app.save_show(before, detail.clone(), Files::AppOnly)).unwrap();
    let episode = wait(fixture.app.episodes(mini.id)).unwrap()[0].id;
    watch(&fixture, library, ItemRef::Episode(episode));
    let season = fixture.store().seasons(of("Dark").id).unwrap()[0].id;
    let lock = vec![BulkChange::Lock(true)];
    let job = fixture.app.start_change(library, vec![ItemRef::Season(season)], lock, Files::AppOnly);
    assert_eq!(fixture.finish(job), []);
    let before = state(&fixture, library);

    becomes_mixed(&fixture, library);

    assert_eq!(state(&fixture, library), before);
    assert_eq!(fixture.titles(library), [] as [&str; 0]);
    let now = wait(fixture.app.show(mini.id)).unwrap().unwrap().show;
    assert_eq!(now.metadata.plot, detail.metadata.plot);
    let episodes = wait(fixture.app.episodes(mini.id)).unwrap();
    assert!(episodes.iter().any(|row| row.id == episode && row.watched));
}

#[test]
fn a_mixed_selection_gets_for_each_title_what_fits_it() {
    let (fixture, library) = scanned(LibraryKind::Mixed, &FILES[..4]);
    fixture.world.add_movie(movie("949", "Heat", 1995));
    fixture.world.add_movie(movie("568", "Apollo 13", 1995));
    let episodes = [(1, 1, "Secrets"), (1, 2, "Lies")];
    fixture.world.add_tvmaze_show(show(id(Provider::Tvmaze, "17861"), "Dark", 2017, &episodes));
    fixture.change_settings(|scrape| scrape.tv_providers = vec![Provider::Tvmaze]);

    let items = everything(&fixture, library);
    let job = fixture.app.start_scrape(library, items.clone(), ScrapeOptions::default(), Files::Write);
    assert_eq!(fixture.finish(job), []);
    let files = fixture.files("Media");
    for name in ["Drama/Heat (1995).nfo", "Series/Dark (2017)/tvshow.nfo", "Series/Dark (2017)/poster.jpg"] {
        assert!(files.iter().any(|file| file == name), "{name} in {files:?}");
    }
    assert_eq!(fixture.scan(library), (JobState::Done, vec![]));
    assert_eq!(everything(&fixture, library), items);

    let plan = wait(fixture.app.preview_rename(library, items.clone())).unwrap();
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    let files = fixture.files("Media");
    for name in ["Heat (1995)/Heat (1995).mkv", "Series/Dark (2017)/Season 01/Dark - S01E01 - Secrets.mkv"] {
        assert!(files.iter().any(|file| file == name), "{name} in {files:?}");
    }
    assert_eq!(fixture.scan(library), (JobState::Done, vec![]));
    assert_eq!(everything(&fixture, library), items);

    fixture.finish(fixture.app.start_change(library, items.clone(), vec![BulkChange::Watched(true)], Files::Write));
    assert!(fixture.movies(library).iter().all(|movie| movie.watched));
    let dark = shows(&fixture, library).remove(0).id;
    assert!(wait(fixture.app.episodes(dark)).unwrap().iter().all(|episode| episode.watched));
    let listed = wait(fixture.app.listed_titles(library, items)).unwrap();
    assert_eq!(listed.len(), 3);
}

#[test]
fn a_movie_and_a_show_of_one_name_stay_apart() {
    let files =
        ["film/Dark (2017).mkv", "film/poster.jpg", "show/tvshow.nfo", "show/poster.jpg", "show/Dark S01E01.mkv"];
    let (fixture, library) = scanned(LibraryKind::Mixed, &files);
    fixture.world.add_movie(movie("1", "Dark", 2017));
    fixture.world.add_tvmaze_show(show(id(Provider::Tvmaze, "2"), "Dark", 2017, &[(1, 1, "Secrets")]));
    fixture.change_settings(|scrape| scrape.tv_providers = vec![Provider::Tvmaze]);
    let items = everything(&fixture, library);
    assert_eq!(items.len(), 2);
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    for (item, known) in items.iter().zip([id(Provider::Tmdb, "1"), id(Provider::Tvmaze, "2")]) {
        assert_eq!(wait(fixture.app.apply_match(*item, known, options.clone(), Files::AppOnly)).unwrap(), []);
    }

    let plan = wait(fixture.app.preview_rename(library, items.clone())).unwrap();
    assert_eq!(plan.items.len(), 2);
    let conflicts = |item: usize| plan.items[item].conflicts.len();
    assert_eq!(conflicts(0), 0);
    assert!(conflicts(1) > 0, "{:?}", plan.items[1]);
    fixture.finish(fixture.app.start_rename(library, plan));
    let left: Vec<_> = fixture.files("Media").iter().map(|file| fixture.read(&format!("Media/{file}"))).collect();
    assert!(files.iter().all(|file| left.iter().any(|content| content == file)), "{left:?}");
    fixture.scan(library);
    assert_eq!(everything(&fixture, library), items);
}

#[test]
fn a_missing_key_for_movies_does_not_stop_the_shows() {
    let (fixture, library) = scanned(LibraryKind::Mixed, &FILES[..4]);
    fixture.secrets.0.lock().unwrap().clear();
    fixture.world.add_tvmaze_show(show(id(Provider::Tvmaze, "17861"), "Dark", 2017, &[(1, 1, "Secrets")]));
    fixture.change_settings(|scrape| scrape.tv_providers = vec![Provider::Tvmaze]);

    let items = everything(&fixture, library);
    let mut errors = fixture.finish(fixture.app.start_scrape(library, items, ScrapeOptions::default(), Files::Write));
    errors.sort_by(|a, b| a.0.cmp(&b.0));

    let missing = |title: &str| (title.to_owned(), ErrorCode::Unauthorized);
    assert_eq!(errors, [missing("Apollo 13"), missing("Heat")]);
    assert_eq!(shows(&fixture, library)[0].year, Some(2017));

    // Without a show among them, no other title can get an answer.
    let movies = fixture.movies(library).into_iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    let job = fixture.app.start_scrape(library, movies, ScrapeOptions::default(), Files::Write);
    assert_eq!(fixture.end_of(job), JobState::Failed);
}

#[test]
fn a_search_goes_by_the_kind_of_the_title() {
    let (fixture, library) = scanned(LibraryKind::Mixed, &FILES[..4]);
    fixture.world.add_movie(movie("1", "Dark", 1990));
    fixture.world.add_tvmaze_show(show(id(Provider::Tvmaze, "2"), "Dark", 2017, &[(1, 1, "Secrets")]));
    fixture.change_settings(|scrape| scrape.tv_providers = vec![Provider::Tvmaze]);
    let query = mm_app::SearchQuery { title: "Dark".to_owned(), ..Default::default() };
    for (item, year) in everything(&fixture, library).into_iter().skip(1).zip([1990, 2017]) {
        let found = wait(fixture.app.search(item, query.clone())).unwrap();
        assert_eq!(found.iter().map(|found| found.year).collect::<Vec<_>>(), [Some(year)]);
    }
}
