//! Scraping, editing and artwork of movies.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::fs;

use common::world::{id, in_set, movie};
use common::{Fixture, fixture, wait};
use mm_app::{BulkChange, Error, ImageChoice, ScrapeOptions, SearchQuery};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::{ErrorCode, JobState};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockableField;
use mm_domain::metadata::Provider;
use mm_domain::rows::AttentionFlag;

fn scanned(files: &[(&str, &str)]) -> (Fixture, LibraryId) {
    let fixture = fixture().with_key();
    for (path, content) in files {
        fixture.write(&format!("Movies/{path}"), content);
    }
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    (fixture, library)
}

fn scrape(fixture: &Fixture, library: LibraryId, title: &str) -> Vec<(String, ErrorCode)> {
    let item = ItemRef::Movie(fixture.movie(library, title).id);
    fixture.finish(fixture.app.start_scrape(library, vec![item], ScrapeOptions::default()))
}

#[test]
fn a_scrape_writes_nfo_and_artwork() {
    let (fixture, library) = scanned(&[("Heat (1995)/Heat (1995).mkv", "video")]);
    fixture.world.add_movie(movie("949", "Heat", 1995));
    fixture.world.add_movie(movie("111", "Heat", 1986));

    assert_eq!(scrape(&fixture, library, "Heat"), []);

    assert_eq!(
        fixture.files("Movies/Heat (1995)"),
        [
            "Heat (1995)-fanart.jpg",
            "Heat (1995)-poster.jpg",
            "Heat (1995).mkv",
            "Heat (1995).nfo",
            "fanart.jpg",
            "poster.jpg"
        ]
    );
    assert!(fixture.read("Movies/Heat (1995)/Heat (1995).nfo").contains("What happens in Heat."));
    let row = &fixture.movies(library)[0];
    assert!(row.poster.is_some() && row.attention.is_empty(), "{:?}", row.attention);
    assert_eq!(row.file_name, "Heat (1995).mkv");
    // Our own files are nothing new for the next scan, and a second scrape downloads nothing.
    let before = fixture.movie(library, "Heat");
    fixture.scan(library);
    scrape(&fixture, library, "Heat");
    assert_eq!(fixture.movie(library, "Heat"), before);
    assert_eq!((fixture.world.downloads().len(), fixture.world.trash().len()), (2, 0));
}

#[test]
fn unknown_tags_survive_an_edit() {
    let (fixture, library) = scanned(&[
        ("Heat (1995)/Heat.mkv", "video"),
        ("Heat (1995)/Heat.nfo", "<movie><title>Heat</title><myskin>x</myskin></movie>"),
    ]);
    let before = fixture.movie(library, "Heat");
    let mut after = before.clone();
    after.metadata.title = "Hitze".to_owned();
    after.user.watched = true;

    // Something else changed the movie since the page was opened.
    let store = fixture.store();
    let mut meanwhile = before.clone();
    meanwhile.metadata.year = Some(1996);
    store.save_movies(&[meanwhile]).unwrap();

    let saved = wait(fixture.app.save_movie(before.clone(), after.clone())).unwrap();

    assert_eq!(saved.problems, []);
    assert_eq!((saved.item.metadata.title.as_str(), saved.item.metadata.year), ("Hitze", Some(1996)));
    assert_eq!(saved.item.locked.fields, [LockableField::Title].into());
    let nfo = fixture.read("Movies/Heat (1995)/Heat.nfo");
    assert!(nfo.contains("<myskin>x</myskin>") && nfo.contains("<title>Hitze</title>"), "{nfo}");

    after.metadata.title = " ".to_owned();
    assert!(matches!(wait(fixture.app.save_movie(before, after)), Err(Error::NoTitle)));
}

#[test]
fn a_locked_title_stays_when_scraped_again() {
    let (fixture, library) = scanned(&[("Heat (1995)/Heat.mkv", "video")]);
    fixture.world.add_movie(movie("949", "Heat", 1995));
    scrape(&fixture, library, "Heat");
    let before = fixture.movie(library, "Heat");
    let mut after = before.clone();
    after.metadata.title = "Mine".to_owned();
    wait(fixture.app.save_movie(before, after)).unwrap();
    fixture.world.change_movies(|movies| movies[0].metadata.plot = Some("New plot".to_owned()));

    assert_eq!(scrape(&fixture, library, "Mine"), []);
    let movie = fixture.movie(library, "Mine");
    assert_eq!(movie.metadata.plot.as_deref(), Some("New plot"));

    let item = vec![ItemRef::Movie(movie.id)];
    fixture.finish(fixture.app.start_change(library, item.clone(), BulkChange::Lock(true)));
    fixture.world.change_movies(|movies| movies[0].metadata.plot = Some("Newer plot".to_owned()));
    assert_eq!(scrape(&fixture, library, "Mine"), []);
    assert_eq!(fixture.movie(library, "Mine").metadata.plot.as_deref(), Some("New plot"));
    let pick = fixture.app.apply_match(item[0], id(Provider::Tmdb, "949"), ScrapeOptions::default());
    assert!(matches!(wait(pick), Err(Error::Locked)));
}

#[test]
fn an_unclear_match_waits_for_the_user() {
    let (fixture, library) = scanned(&[("Heat/Heat.mkv", "video"), ("Up (2009)/Up.mkv", "other")]);
    fixture.world.add_movie(movie("949", "Heat", 1995));
    fixture.world.add_movie(movie("111", "Heat", 1986));
    fixture.world.add_movie(movie("14160", "Up", 2009));
    let items: Vec<_> = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();

    let errors = fixture.finish(fixture.app.start_scrape(library, items, ScrapeOptions::default()));

    assert_eq!(errors, [("Heat".to_owned(), ErrorCode::NoMatch)]);
    assert!(fixture.movies(library)[0].attention.contains(&AttentionFlag::NeedsReview));
    assert!(fixture.movie(library, "Up").metadata.plot.is_some());
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    let candidates = wait(fixture.app.suggestions(item)).unwrap();
    assert_eq!(candidates.iter().map(|found| found.year).collect::<Vec<_>>(), [Some(1995), Some(1986)]);
    let query = SearchQuery { title: "tmdb-111".to_owned(), ..SearchQuery::default() };
    assert_eq!(wait(fixture.app.search(library, query)).unwrap()[0].year, Some(1986));

    // The wrong one first: nothing of it stays after the correction.
    wait(fixture.app.apply_match(item, candidates[1].id.clone(), ScrapeOptions::default())).unwrap();
    fixture.finish(fixture.app.start_artwork(library, vec![item], None));
    fixture.world.change_movies(|movies| movies[0].metadata.plot = None);
    wait(fixture.app.apply_match(item, candidates[0].id.clone(), ScrapeOptions::default())).unwrap();
    let last = fixture.app.jobs().last().unwrap().progress.id;
    fixture.finish(last);
    let heat = fixture.movie(library, "Heat");
    assert_eq!((heat.metadata.year, heat.metadata.plot), (Some(1995), None));
    assert_eq!(fixture.read("Movies/Heat/poster.jpg"), "https://images.test/949-poster.jpg");
    assert!(!fixture.movies(library)[0].attention.contains(&AttentionFlag::NeedsReview));
}

#[test]
fn a_damaged_nfo_is_only_replaced_when_the_user_says_so() {
    let broken = "<movie><title>Heat</title><plot>unfinished";
    let (fixture, library) = scanned(&[("Heat (1995)/Heat.mkv", "video"), ("Heat (1995)/Heat.nfo", broken)]);
    let item = vec![ItemRef::Movie(fixture.movies(library)[0].id)];
    let title = fixture.movies(library)[0].title.clone();

    let errors = fixture.finish(fixture.app.start_nfo_write(library, item.clone(), false));
    assert_eq!(errors, [(title, ErrorCode::InvalidData)]);
    assert_eq!(fixture.read("Movies/Heat (1995)/Heat.nfo"), broken);

    assert_eq!(fixture.finish(fixture.app.start_nfo_write(library, item, true)), []);
    assert!(fixture.read("Movies/Heat (1995)/Heat.nfo").contains("</movie>"));
}

#[test]
fn the_user_can_pick_and_remove_images() {
    let (fixture, library) = scanned(&[
        ("Heat (1995)/Heat.mkv", "video"),
        ("Heat (1995)/poster.png", "old"),
        ("Alone.mkv", "a"),
        ("Two.mkv", "bb"),
    ]);
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    let url = ImageChoice::Url("https://images.test/mine.jpg".to_owned());
    wait(fixture.app.set_artwork(item, ArtworkKind::Poster, url.clone())).unwrap();
    assert_eq!(
        fixture.files("Movies/Heat (1995)"),
        ["Heat-poster.jpg", "Heat.mkv", "poster.jpg"],
        "the old one is in the trash"
    );
    assert_eq!(fixture.world.trash(), ["poster.png"]);

    wait(fixture.app.remove_artwork(item, ArtworkKind::Poster)).unwrap();
    assert_eq!(fixture.files("Movies/Heat (1995)"), ["Heat.mkv"]);
    assert_eq!(fixture.movies(library).iter().find(|movie| movie.title == "Heat").unwrap().poster, None);

    // Among other movies, only names with the video name are clear.
    let alone = ItemRef::Movie(fixture.movie(library, "Alone").id);
    wait(fixture.app.set_artwork(alone, ArtworkKind::Poster, url)).unwrap();
    assert_eq!(fixture.files("Movies"), ["Alone-poster.jpg", "Alone.mkv", "Heat (1995)/Heat.mkv", "Two.mkv"]);
    let text = ImageChoice::File(fixture.path("Movies/Two.mkv"));
    assert!(matches!(wait(fixture.app.set_artwork(alone, ArtworkKind::Poster, text)), Err(Error::File(_))));
}

#[test]
fn sets_come_from_the_provider_and_can_be_changed() {
    let (fixture, library) =
        scanned(&[("Alien (1979)/a.mkv", "a"), ("Aliens (1986)/b.mkv", "bb"), ("Up (2009)/c.mkv", "c")]);
    fixture.world.add_movie(in_set(movie("348", "Alien", 1979), "8091", "Alien Collection"));
    fixture.world.add_movie(in_set(movie("679", "Aliens", 1986), "8091", "Alien Collection"));
    let items = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    fixture.finish(fixture.app.start_scrape(library, items, ScrapeOptions::default()));

    let sets = wait(fixture.app.movie_sets()).unwrap();
    assert_eq!(sets.len(), 1);
    let mut set = sets[0].clone();
    assert_eq!((set.name.as_str(), set.movies.len()), ("Alien Collection", 2));

    let up = fixture.movie(library, "Up").id;
    set.name = "Space".to_owned();
    set.movies = vec![up, set.movies[0]];
    let saved = wait(fixture.app.save_movie_set(set.clone())).unwrap();
    assert_eq!((saved.item.movies.clone(), saved.problems), (set.movies, Vec::new()));
    assert!(fixture.read("Movies/Up (2009)/c.nfo").contains("Space"));
    assert!(!fixture.read("Movies/Aliens (1986)/b.nfo").contains("Collection"));
    // The renamed set is still the one of the provider, and who left it stays out.
    scrape(&fixture, library, "Alien");
    scrape(&fixture, library, "Aliens");
    let sets = wait(fixture.app.movie_sets()).unwrap();
    assert_eq!(sets.iter().map(|set| (set.name.as_str(), set.movies.len())).collect::<Vec<_>>(), [("Space", 2)]);

    wait(fixture.app.remove_movie_set(sets[0].id)).unwrap();
    assert_eq!(fixture.movie(library, "Up").metadata.set, None);
    assert_eq!(wait(fixture.app.movie_sets()).unwrap(), []);
}

#[test]
fn many_movies_change_at_once() {
    let (fixture, library) = scanned(&[("Heat (1995)/Heat.mkv", "video"), ("Up (2009)/Up.mkv", "other")]);
    let mut items: Vec<_> = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    items.push(ItemRef::Movie(mm_domain::ids::MovieId(99)));
    let change = |change| fixture.finish(fixture.app.start_change(library, items.clone(), change));

    assert_eq!(change(BulkChange::Watched(true)), [(String::new(), ErrorCode::NotFound)]);
    change(BulkChange::AddTags(vec!["Kids".to_owned(), "kids ".to_owned()]));
    let heat = fixture.movie(library, "Heat");
    assert_eq!((heat.user.watched, heat.user.play_count, heat.metadata.tags), (true, 1, vec!["Kids".to_owned()]));
    assert!(fixture.read("Movies/Up (2009)/Up.nfo").contains("<watched>true</watched>"));
    change(BulkChange::RemoveTags(vec!["KIDS".to_owned()]));
    change(BulkChange::Watched(false));
    let heat = fixture.movie(library, "Heat");
    assert_eq!((heat.user.play_count, heat.user.last_played, heat.metadata.tags.len()), (0, None, 0));
}

#[test]
fn a_folder_that_is_offline_only_fails_its_own_items() {
    let fixture = fixture();
    fixture.write("one/Heat (1995)/Heat.mkv", "video");
    fixture.write("two/Up (2009)/Up.mkv", "other");
    let library = common::library("Movies", LibraryKind::Movies, &[&fixture.path("one"), &fixture.path("two")]);
    let library = wait(fixture.app.save_library(library)).unwrap();
    fixture.scan(library);
    fs::rename(fixture.path("two"), fixture.path("away")).unwrap();

    let items: Vec<_> = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    let job = fixture.app.start_nfo_write(library, items, false);

    assert_eq!(fixture.finish(job), [("Up".to_owned(), ErrorCode::NotFound)]);
    assert_eq!(fixture.end_of(job), JobState::Done);
    assert!(fixture.path("one/Heat (1995)/Heat.nfo").exists() && !fixture.path("two").exists());
}

#[test]
fn trash_takes_the_folder_only_when_nothing_else_is_in_it() {
    let (fixture, library) = scanned(&[
        ("Heat (1995)/Heat.mkv", "video"),
        ("Heat (1995)/poster.jpg", "p"),
        ("Alone.mkv", "a"),
        ("Alone.nfo", "<movie><title>Alone</title></movie>"),
        ("Two.mkv", "bb"),
    ]);
    let items = ["Heat", "Alone"].map(|title| ItemRef::Movie(fixture.movie(library, title).id)).to_vec();
    assert_eq!(fixture.finish(fixture.app.start_trash(library, items)), []);
    assert_eq!(fixture.world.trash(), ["Alone.mkv", "Alone.nfo", "Heat (1995)"]);
    assert_eq!(
        (fixture.files("Movies"), fixture.titles(library)),
        (vec!["Two.mkv".to_owned()], vec!["Two".to_owned()])
    );
}

#[test]
fn without_a_key_nothing_is_scraped() {
    let (fixture, library) = scanned(&[("Heat (1995)/Heat.mkv", "video")]);
    wait(fixture.app.set_api_key(Provider::Tmdb, String::new())).unwrap();
    let items = vec![ItemRef::Movie(fixture.movies(library)[0].id)];
    let job = fixture.app.start_scrape(library, items, ScrapeOptions::default());
    assert_eq!(fixture.end_of(job), JobState::Failed);
    assert_eq!(fixture.app.job_errors(job)[0].code, ErrorCode::Unauthorized);
    assert!(matches!(wait(fixture.app.test_api_key(Provider::Tmdb)), Err(Error::Provider(_))));
}
