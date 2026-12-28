//! Movie sets: their movies, and their folder with NFO and artwork.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::world::id;
use common::world::{in_set, movie};
use common::{Fixture, library, scraped_set, with_info_folder};
use common::{movies_in, scrape, wait};
use mm_app::{Files, ScrapeOptions};
use mm_domain::ids::{ItemRef, LibraryId, MovieSetId};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockedFields;
use mm_domain::metadata::Provider;
use mm_domain::movies::{MovieSet, SetMovie};
use mm_domain::scraped::ScrapedMovieSet;
use std::path::Path;
use time::macros::date;

#[test]
fn sets_come_from_the_provider_and_can_be_changed() {
    let (fixture, library) =
        movies_in(&[("Alien (1979)/a.mkv", "a"), ("Aliens (1986)/b.mkv", "bb"), ("Up (2009)/c.mkv", "c")]);
    fixture.world.add_movie(in_set(movie("348", "Alien", 1979), "8091", "Alien Collection"));
    fixture.world.add_movie(in_set(movie("679", "Aliens", 1986), "8091", "Alien Collection"));
    let items = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    fixture.finish(fixture.app.start_scrape(library, items, ScrapeOptions::default(), Files::Write));

    let sets = wait(fixture.app.movie_sets()).unwrap();
    assert_eq!(sets.len(), 1);
    let before = sets[0].clone();
    let mut set = before.clone();
    assert_eq!((set.name.as_str(), set.movies.len()), ("Alien Collection", 2));

    let up = fixture.movie(library, "Up").id;
    set.name = "Space".to_owned();
    set.movies = vec![up, set.movies[0]];
    let saved = wait(fixture.app.save_movie_set(before, set.clone(), Files::Write)).unwrap();
    assert_eq!((saved.item.movies.clone(), saved.problems), (set.movies, Vec::new()));
    assert!(fixture.read("Movies/Up (2009)/c.nfo").contains("Space"));
    assert!(!fixture.read("Movies/Aliens (1986)/b.nfo").contains("Collection"));
    // The renamed set is still the one of the provider, and who left it stays out.
    scrape(&fixture, library, "Alien");
    scrape(&fixture, library, "Aliens");
    let sets = wait(fixture.app.movie_sets()).unwrap();
    assert_eq!(sets.iter().map(|set| (set.name.as_str(), set.movies.len())).collect::<Vec<_>>(), [("Space", 2)]);

    wait(fixture.app.remove_movie_set(sets[0].id, Files::Write)).unwrap();
    assert_eq!(fixture.movie(library, "Up").metadata.set, None);
    assert_eq!(wait(fixture.app.movie_sets()).unwrap(), []);
}

#[test]
fn a_stale_page_neither_throws_out_nor_brings_back_movies() {
    let (fixture, library) =
        movies_in(&[("Alien (1979)/a.mkv", "a"), ("Aliens (1986)/b.mkv", "bb"), ("Up (2009)/c.mkv", "c")]);
    fixture.world.add_movie(in_set(movie("348", "Alien", 1979), "8091", "Alien Collection"));
    fixture.world.add_movie(in_set(movie("679", "Aliens", 1986), "8091", "Alien Collection"));
    fixture.world.add_movie(in_set(movie("14160", "Up", 2009), "8091", "Alien Collection"));
    scrape(&fixture, library, "Alien");
    scrape(&fixture, library, "Aliens");
    let page = wait(fixture.app.movie_sets()).unwrap().remove(0);
    let [alien, aliens, up] = ["Alien", "Aliens", "Up"].map(|title| fixture.movie(library, title).id);
    scrape(&fixture, library, "Up");

    let renamed = MovieSet { name: "Space".to_owned(), ..page.clone() };
    let saved = wait(fixture.app.save_movie_set(page.clone(), renamed, Files::Write)).unwrap().item;
    assert_eq!((saved.name.as_str(), saved.movies.len()), ("Space", 3));
    assert_eq!(fixture.movie(library, "Up").locked.fields.len(), 0);

    let turned = MovieSet { movies: vec![aliens, alien], ..page.clone() };
    let saved = wait(fixture.app.save_movie_set(page, turned, Files::Write)).unwrap().item;
    assert_eq!((saved.name.as_str(), saved.movies.clone()), ("Space", vec![aliens, alien, up]));

    // One leaves while a page still shows it.
    let without = MovieSet { movies: vec![aliens, up], ..saved.clone() };
    wait(fixture.app.save_movie_set(saved.clone(), without, Files::Write)).unwrap();
    let turned = MovieSet { movies: vec![up, alien, aliens], ..saved.clone() };
    assert_eq!(wait(fixture.app.save_movie_set(saved, turned, Files::Write)).unwrap().item.movies, [up, aliens]);
}

#[test]
fn a_set_has_its_files_in_its_folder_and_takes_them_along() {
    for info in ["Movies/Sets", "Elsewhere"] {
        let (fixture, library, set) = with_info_folder(info);
        fixture.world.add_set(scraped_set());
        let scrape =
            fixture.app.start_scrape(library, vec![ItemRef::MovieSet(set.id)], ScrapeOptions::default(), Files::Write);
        assert_eq!(fixture.finish(scrape), []);
        let files = fixture.files(&format!("{info}/Alien Collection"));
        assert!(files.iter().any(|file| Path::new(file).extension().is_some_and(|name| name == "nfo")), "{files:?}");
        assert!(files.contains(&"poster.jpg".to_owned()), "{files:?}");

        let before = wait(fixture.app.movie_sets()).unwrap().remove(0);
        assert_eq!(before.plot.as_deref(), Some("In space."));
        let after = MovieSet { name: "Space".to_owned(), ..before.clone() };
        let saved = wait(fixture.app.save_movie_set(before.clone(), after, Files::Write)).unwrap();

        assert_eq!(saved.problems, []);
        assert!(!fixture.path(info).join("Alien Collection").exists());
        assert_eq!(fixture.files(&format!("{info}/Space")), files);
        assert_eq!(saved.item.files.len(), before.files.len());
        assert!(saved.item.files.iter().all(|file| file.path.starts_with("Sets/Space")), "{:?}", saved.item.files);
    }
}

#[test]
fn a_set_without_nfo_and_artwork_gets_no_folder() {
    let (fixture, _, set) = with_info_folder("Elsewhere");
    let mut settings = wait(fixture.app.settings()).unwrap();
    settings.default_profile.write_nfo = false;
    wait(fixture.app.save_settings(settings)).unwrap();
    let after = MovieSet { plot: Some("Mine".to_owned()), ..set.clone() };
    assert_eq!(wait(fixture.app.save_movie_set(set, after, Files::Write)).unwrap().problems, []);
    assert_eq!(std::fs::read_dir(fixture.path("Elsewhere")).unwrap().count(), 0);
}

#[test]
fn a_renamed_set_does_not_take_the_folder_of_another_one() {
    let (fixture, _, set) = with_info_folder("Movies/Sets");
    let described = MovieSet { plot: Some("Mine".to_owned()), ..set.clone() };
    let set = wait(fixture.app.save_movie_set(set, described, Files::Write)).unwrap().item;
    fixture.write("Movies/Sets/Space/poster.jpg", "of someone else");
    let after = MovieSet { name: "Space".to_owned(), ..set.clone() };
    let problems = wait(fixture.app.save_movie_set(set, after, Files::Write)).unwrap().problems;
    assert_eq!(problems[0].code, mm_domain::jobs::ErrorCode::TargetExists);
    assert_eq!(fixture.read("Movies/Sets/Space/poster.jpg"), "of someone else");
    assert!(fixture.path("Movies/Sets/Alien Collection").exists());
}

/// The folder for the files of sets is the root, and the movies lie in a folder with the name of their set.
fn in_the_root() -> (Fixture, LibraryId, MovieSet) {
    let fixture = common::fixture().with_key();
    fixture.write("Movies/Alien Collection/Alien (1979)/a.mkv", "a");
    fixture.write("Movies/Alien Collection/Aliens (1986)/b.mkv", "bb");
    fixture.write("Movies/Alien Collection/notes.txt", "mine");
    let mut movies = library("Movies", LibraryKind::Movies, &[&fixture.path("Movies")]);
    movies.set_info_folder = Some(fixture.path("Movies"));
    let library = wait(fixture.app.save_library(movies)).unwrap();
    fixture.scan(library);
    fixture.world.add_movie(in_set(movie("348", "Alien", 1979), "8091", "Alien Collection"));
    fixture.world.add_movie(in_set(movie("679", "Aliens", 1986), "8091", "Alien Collection"));
    fixture.world.add_set(scraped_set());
    let items = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    fixture.finish(fixture.app.start_scrape(library, items, options, Files::Write));
    let set = wait(fixture.app.movie_sets()).unwrap().remove(0);
    let scrape =
        fixture.app.start_scrape(library, vec![ItemRef::MovieSet(set.id)], ScrapeOptions::default(), Files::Write);
    assert_eq!(fixture.finish(scrape), []);
    let set = wait(fixture.app.movie_sets()).unwrap().remove(0);
    (fixture, library, set)
}

#[test]
fn a_renamed_set_leaves_movies_and_other_files_where_they_are() {
    let (fixture, library, set) = in_the_root();
    let after = MovieSet { name: "Space".to_owned(), ..set.clone() };

    let saved = wait(fixture.app.save_movie_set(set, after, Files::Write)).unwrap();

    assert_eq!(saved.problems, []);
    let alien = fixture.movie(library, "Alien");
    assert_eq!(alien.folder, Path::new("Alien Collection/Alien (1979)"));
    assert!(alien.files.iter().all(|file| fixture.path("Movies").join(&file.path).exists()), "{:?}", alien.files);
    assert_eq!(fixture.read("Movies/Alien Collection/notes.txt"), "mine");
    let own = fixture.files("Movies/Space");
    assert!(own.contains(&"poster.jpg".to_owned()) && own.contains(&"collection.nfo".to_owned()), "{own:?}");
    let left = fixture.files("Movies/Alien Collection");
    assert!(!left.contains(&"poster.jpg".to_owned()) && !left.contains(&"collection.nfo".to_owned()), "{left:?}");
    assert!(saved.item.files.iter().all(|file| file.path.starts_with("Space")), "{:?}", saved.item.files);
}

#[test]
fn a_removed_set_leaves_all_files_where_they_are() {
    let (fixture, library, set) = in_the_root();
    let before = fixture.files("Movies");
    wait(fixture.app.remove_movie_set(set.id, Files::Write)).unwrap();
    assert_eq!(fixture.files("Movies"), before);
    assert_eq!(fixture.world.trash().len(), 0);
    assert_eq!(fixture.movies(library).len(), 2);
}

/// Of 2026-12-28: three movies that are out, one with a date in the far future and one without any.
fn with_movies(set: ScrapedMovieSet) -> ScrapedMovieSet {
    let listed = |tmdb: &str, title: &str, release_date| SetMovie {
        id: id(Provider::Tmdb, tmdb),
        title: title.to_owned(),
        release_date,
    };
    let movies = vec![
        listed("348", "Alien", Some(date!(1979 - 05 - 25))),
        listed("679", "Aliens", Some(date!(1986 - 07 - 18))),
        listed("8077", "Alien 3", Some(date!(1992 - 05 - 22))),
        listed("1", "Alien Forever", Some(date!(9999 - 01 - 01))),
        listed("2", "Alien Someday", None),
    ];
    ScrapedMovieSet { movies, ..set }
}

/// Titles that nobody owns, and whether they are out.
fn holes(fixture: &Fixture) -> Vec<(String, bool)> {
    let today = date!(2026 - 12 - 28);
    let lists = wait(fixture.app.set_lists()).unwrap();
    let nobodys = lists.into_values().flatten().filter(|listed| listed.owners.is_empty());
    nobodys.map(|listed| (listed.movie.title.clone(), listed.is_missing(today))).collect()
}

fn wait_for_holes(fixture: &Fixture, count: usize) {
    for _ in 0..10_000 {
        if holes(fixture).len() == count {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("still {:?}", holes(fixture));
}

fn holes_of(titles: &[(&str, bool)]) -> Vec<(String, bool)> {
    titles.iter().map(|(title, is_missing)| ((*title).to_owned(), *is_missing)).collect()
}

const LATER: [(&str, bool); 2] = [("Alien Forever", false), ("Alien Someday", false)];

#[test]
fn matched_movies_bring_the_list_of_their_set_once() {
    let (fixture, library) = movies_in(&[("Alien (1979)/a.mkv", "a"), ("Aliens (1986)/b.mkv", "bb")]);
    fixture.world.add_movie(in_set(movie("348", "Alien", 1979), "8091", "Alien Collection"));
    fixture.world.add_movie(in_set(movie("679", "Aliens", 1986), "8091", "Alien Collection"));
    // The set stays out of this one.
    fixture.world.add_movie(movie("8077", "Alien 3", 1992));
    let items: Vec<_> = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();

    // The provider does not know the set: the movies are matched all the same.
    let job = fixture.app.start_scrape(library, items.clone(), ScrapeOptions::default(), Files::Write);
    assert_eq!(fixture.finish(job), []);
    assert_eq!(fixture.movies(library).iter().filter(|movie| movie.set_id.is_some()).count(), 2);
    assert_eq!((fixture.world.asked_lists().len(), holes(&fixture)), (1, vec![]));

    fixture.world.add_set(with_movies(scraped_set()));
    for _ in 0..2 {
        assert_eq!(
            fixture.finish(fixture.app.start_scrape(library, items.clone(), ScrapeOptions::default(), Files::Write)),
            []
        );
    }
    assert_eq!(fixture.world.asked_lists().len(), 2, "one request, and none for a list that is known");
    assert_eq!(holes(&fixture), holes_of(&[&[("Alien 3", true)], &LATER[..]].concat()));
    assert!(!fixture.read("Movies/Alien (1979)/a.nfo").contains("Alien 3"));

    // In another library, and in no set.
    fixture.write("More/Alien 3 (1992)/c.mkv", "ccc");
    let more = fixture.add_library("More", LibraryKind::Movies);
    fixture.scan(more);
    scrape(&fixture, more, "Alien 3");
    assert_eq!(holes(&fixture), holes_of(&LATER));
    let alien_3 = ItemRef::Movie(fixture.movie(more, "Alien 3").id);
    wait(fixture.app.remove_items(vec![alien_3])).unwrap();
    assert_eq!(holes(&fixture)[0], ("Alien 3".to_owned(), true));
}

#[test]
fn a_picked_movie_brings_the_list_and_another_collection_replaces_it() {
    let (fixture, library) = movies_in(&[("Alien (1979)/a.mkv", "a")]);
    fixture.world.add_movie(in_set(movie("348", "Alien", 1979), "8091", "Alien Collection"));
    fixture.world.add_set(with_movies(scraped_set()));
    let alien = ItemRef::Movie(fixture.movies(library)[0].id);
    // Neither the pick nor its undo waits for the list, and a list on its way does not keep the app from ending.
    fixture.world.hold_title("list 8091");
    let pick = || {
        wait(fixture.app.apply_match(alien, id(Provider::Tmdb, "348"), ScrapeOptions::default(), Files::Write)).unwrap()
    };
    pick();
    wait(fixture.app.undo_match(alien, Files::Write)).unwrap();
    pick();
    assert_eq!(holes(&fixture).len(), 0);
    fixture.world.let_go();
    wait_for_holes(&fixture, 4);

    let set = ItemRef::MovieSet(wait(fixture.app.movie_sets()).unwrap()[0].id);
    let pick = |collection: &str| {
        wait(fixture.app.apply_match(set, id(Provider::Tmdb, collection), ScrapeOptions::default(), Files::Write))
            .unwrap();
        holes(&fixture).len()
    };
    fixture.world.change_sets(|sets| sets[0].movies.truncate(3));
    assert_eq!(pick("8091"), 2, "a new list replaces the old one");
    fixture.world.change_sets(|sets| sets[0].movies.clear());
    assert_eq!(pick("8091"), 2, "nothing is no news");
    fixture.world.add_set(ScrapedMovieSet { ids: vec![id(Provider::Tmdb, "9")], ..scraped_set() });
    assert_eq!(pick("9"), 0);
}

#[test]
fn sets_from_before_get_their_lists_without_touching_files() {
    let (fixture, library, set) = with_info_folder("Movies/Sets");
    fixture.world.add_set(with_movies(scraped_set()));
    let locked = MovieSet { locked: LockedFields { all: true, ..set.locked.clone() }, ..set.clone() };
    for lock in [false, true] {
        if lock {
            wait(fixture.app.remove_movie_set(set.id, Files::Write)).unwrap();
            let new = MovieSet { id: MovieSetId::NEW, ..locked.clone() };
            wait(fixture.app.save_movie_set(new.clone(), new, Files::Write)).unwrap();
        }
        assert_eq!(holes(&fixture), []);
        let id = wait(fixture.app.movie_sets()).unwrap()[0].id;
        let files = fixture.files("Movies");
        let job = fixture.app.start_scrape(
            library,
            vec![ItemRef::MovieSet(id)],
            ScrapeOptions::for_set_lists(),
            Files::AppOnly,
        );
        assert_eq!(fixture.finish(job), []);
        assert_eq!((holes(&fixture).len(), fixture.files("Movies")), (3, files));
    }
}

#[test]
fn a_list_on_its_way_does_not_keep_the_app_from_ending() {
    let (fixture, library) = movies_in(&[("Alien (1979)/a.mkv", "a")]);
    fixture.world.add_movie(in_set(movie("348", "Alien", 1979), "8091", "Alien Collection"));
    fixture.world.hold_title("list 8091");
    let alien = ItemRef::Movie(fixture.movies(library)[0].id);
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    wait(fixture.app.apply_match(alien, id(Provider::Tmdb, "348"), options, Files::Write)).unwrap();
    fixture.world.wait_for_title("list 8091");
    let start = std::time::Instant::now();
    assert!(fixture.app.finish(std::time::Duration::from_secs(5)));
    drop(fixture);
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn a_set_without_id_gets_its_list_without_touching_files() {
    let nfo = "<movie><title>Alien</title><set><name>Alien Collection</name></set><mine>1</mine></movie>";
    let (fixture, library) = movies_in(&[("Alien (1979)/a.mkv", "a"), ("Alien (1979)/a.nfo", nfo)]);
    fixture.world.add_set(with_movies(scraped_set()));
    let set = wait(fixture.app.movie_sets()).unwrap().remove(0);
    assert_eq!(set.ids, []);
    let files = fixture.files("Movies");
    let job = fixture.app.start_scrape(
        library,
        vec![ItemRef::MovieSet(set.id)],
        ScrapeOptions::for_set_lists(),
        Files::AppOnly,
    );
    assert_eq!(fixture.finish(job), []);
    let found = wait(fixture.app.movie_sets()).unwrap().remove(0);
    assert_eq!(found, MovieSet { ids: vec![id(Provider::Tmdb, "8091")], ..set });
    assert_eq!(holes(&fixture).len(), 4, "all but the one with the same name and year");
    assert_eq!((fixture.read("Movies/Alien (1979)/a.nfo").as_str(), fixture.files("Movies")), (nfo, files));
}

#[test]
fn a_match_writes_the_nfo_of_a_set_again_when_nothing_else_is_new() {
    let (fixture, library, set) = with_info_folder("Elsewhere");
    fixture.world.add_set(scraped_set());
    // No folder can be made there.
    fixture.write("Elsewhere/Alien Collection", "in the way");
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    let job = fixture.app.start_scrape(library, vec![ItemRef::MovieSet(set.id)], options, Files::Write);
    assert_eq!(fixture.finish(job).len(), 1);
    std::fs::remove_file(fixture.path("Elsewhere/Alien Collection")).unwrap();
    assert_eq!(fixture.finish(fixture.app.retry_job(job, Files::Write).unwrap()), []);
    assert_ne!(fixture.files("Elsewhere/Alien Collection"), Vec::<String>::new());
}

#[test]
fn a_retry_writes_the_movie_that_failed_in_the_match_of_its_set() {
    let (fixture, library, set) = with_info_folder("Elsewhere");
    fixture.world.add_set(ScrapedMovieSet { name: "Alien Anthology".to_owned(), ..scraped_set() });
    let nfo = fixture.path("Movies/Alien (1979)/a.nfo");
    std::fs::remove_file(&nfo).unwrap();
    std::fs::create_dir(&nfo).unwrap();
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    let job = fixture.app.start_scrape(library, vec![ItemRef::MovieSet(set.id)], options, Files::Write);
    let failed = |job| fixture.finish(job).into_iter().map(|(label, _)| label).collect::<Vec<_>>();
    assert_eq!(failed(job), ["Alien"]);

    let again = fixture.app.retry_job(job, Files::Write).unwrap();
    assert_eq!(failed(again), ["Alien"], "still in the way");
    std::fs::remove_dir(&nfo).unwrap();
    assert_eq!(failed(fixture.app.retry_job(again, Files::Write).unwrap()), Vec::<String>::new());
    assert!(fixture.read("Movies/Alien (1979)/a.nfo").contains("Alien Anthology"));
}
