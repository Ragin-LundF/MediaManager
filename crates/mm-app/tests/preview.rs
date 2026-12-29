//! The preview of what is written: it changes nothing, and what it shows is what happens.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use common::world::{actor, id, movie, picture, show};
use common::{Fixture, movies_in, scrape, scraped_set, wait, with_info_folder};
use mm_app::{
    BulkChange, DownloadedImage, Error, FileChangeKind, Files, ImageChoice, ImageKind, ItemWork, ScrapeOptions,
    WordList, WritePreview,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_domain::metadata::Provider;
use mm_domain::movies::{Movie, MovieSet};
use mm_domain::profile::MediaServer;

type Tree = BTreeMap<PathBuf, Vec<u8>>;

fn tree(fixture: &Fixture, folder: &str) -> Tree {
    let read = |path: String| (PathBuf::from(&path), fs::read(fixture.path(folder).join(&path)).unwrap());
    fixture.files(folder).into_iter().map(read).collect()
}

/// Everything the app knows of a library, in words.
fn knowledge(fixture: &Fixture, library: LibraryId) -> String {
    let movies: Vec<Movie> =
        fixture.movies(library).iter().map(|row| wait(fixture.app.movie(row.id)).unwrap().unwrap()).collect();
    let shows = wait(fixture.app.shows(Some(library))).unwrap();
    let shows: Vec<_> = shows
        .iter()
        .map(|row| (wait(fixture.app.show(row.id)).unwrap(), wait(fixture.app.episodes(row.id)).unwrap()))
        .collect();
    format!("{:?}{movies:?}{shows:?}", wait(fixture.app.movie_sets()).unwrap())
}

/// Runs `act` as a preview, which must change nothing, and then for real: exactly what was shown must happen.
fn shown_is_done(fixture: &Fixture, library: LibraryId, folder: &str, act: impl Fn(Files)) -> WritePreview {
    let (files, items) = (tree(fixture, folder), knowledge(fixture, library));
    let preview = WritePreview::default();
    let jobs = fixture.app.jobs();
    while is_busy(fixture) {}
    act(Files::Preview(preview.clone()));
    assert_eq!(fixture.events.try_recv().ok(), None, "nobody hears of a preview");
    assert_eq!(fixture.app.jobs(), jobs, "a preview starts no job");
    assert_eq!(tree(fixture, folder), files, "a preview touches no file");
    assert_eq!(knowledge(fixture, library), items, "a preview is not stored");
    assert!(!preview.is_empty());

    act(Files::Shown(preview.clone()));
    if let Some(job) = fixture.app.jobs().last() {
        fixture.finish(job.progress.id);
    }
    let now = tree(fixture, folder);
    let mut expected = files;
    for change in preview.changes() {
        let path = change.path.clone();
        match &change.kind {
            FileChangeKind::New | FileChangeKind::Replaced => {
                let is_new = change.kind == FileChangeKind::New;
                assert_eq!(expected.contains_key(&path), !is_new, "{change:?}");
                if change.has_texts() {
                    let (old, new) = preview.texts(&change).unwrap();
                    assert_eq!(old.map(String::into_bytes).as_ref(), expected.get(&path), "{change:?}");
                    assert_eq!(new.as_bytes(), now[&path], "{change:?}");
                }
                expected.insert(path.clone(), now[&path].clone());
            }
            FileChangeKind::Trashed => expected.retain(|file, _| !file.starts_with(&path)),
            FileChangeKind::Moved(from) => {
                let moved = expected.into_iter().map(|(file, content)| match file.strip_prefix(from) {
                    Ok(rest) if rest.as_os_str().is_empty() => (path.clone(), content),
                    Ok(rest) => (path.join(rest), content),
                    Err(_) => (file, content),
                });
                expected = moved.collect();
            }
            FileChangeKind::Left => {}
            FileChangeKind::Deleted | FileChangeKind::Tags => panic!("no preview knows that: {change:?}"),
        }
    }
    assert_eq!(now, expected, "nothing else happened");
    preview
}

/// Whether something was still going on: names are compared in the background after every change.
fn is_busy(fixture: &Fixture) -> bool {
    std::thread::sleep(std::time::Duration::from_millis(50));
    std::iter::from_fn(|| fixture.events.try_recv().ok()).count() > 0
}

fn paths(preview: &WritePreview) -> Vec<(String, FileChangeKind)> {
    let changes = preview.changes().into_iter();
    changes.map(|change| (change.path.to_str().unwrap().to_owned(), change.kind)).collect()
}

/// A movie with an NFO that has something the app does not know.
fn heat() -> (Fixture, LibraryId) {
    movies_in(&[
        ("Heat (1995)/Heat.mkv", "video"),
        ("Heat (1995)/Heat.nfo", "<movie><title>Heat</title><mine>kept</mine></movie>"),
        ("Heat (1995)/poster.jpg", "old poster"),
    ])
}

fn retitled(fixture: &Fixture, library: LibraryId) -> (Movie, Movie) {
    let before = fixture.movie(library, "Heat");
    let mut after = before.clone();
    "Heat!".clone_into(&mut after.metadata.title);
    (before, after)
}

#[test]
fn an_edited_movie_is_written_as_shown() {
    let (fixture, library) = heat();
    let (before, after) = retitled(&fixture, library);
    let preview = shown_is_done(&fixture, library, "Movies", |files| {
        wait(fixture.app.save_movie(before.clone(), after.clone(), files)).unwrap();
    });
    assert_eq!(preview.changes()[0].title, "Heat!");
    assert!(fixture.read("Movies/Heat (1995)/Heat.nfo").contains("<mine>kept</mine>"));
}

#[test]
fn a_match_is_written_as_shown_and_the_provider_is_asked_once() {
    let (fixture, library) = heat();
    fixture.world.add_movie(movie("949", "Heat", 1995));
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    let act = |files| {
        let pick = fixture.app.apply_match(item, id(Provider::Tmdb, "949"), ScrapeOptions::default(), files);
        wait(pick).unwrap();
        // The answer is known by now.
        fixture.world.change_movies(Vec::clear);
    };
    let preview = shown_is_done(&fixture, library, "Movies", act);
    let shown = paths(&preview);
    assert!(shown.contains(&("Heat (1995)/fanart.jpg".to_owned(), FileChangeKind::New)), "{shown:?}");
    assert!(preview.changes().iter().all(|change| change.is_later != change.has_texts()), "images come afterwards");

    let preview = shown_is_done(&fixture, library, "Movies", |files| {
        wait(fixture.app.undo_match(item, files)).unwrap();
    });
    assert_eq!(preview.changes().len(), 1);
}

#[test]
fn more_backdrops_and_actors_are_in_the_question_too() {
    let (fixture, library) = movies_in(&[
        ("Heat (1995)/Heat.mkv", "video"),
        ("Heat (1995)/extrafanart/fanart1.jpg", "of another match"),
        ("Heat (1995)/.actors/Ada_Marlow.png", "of another program"),
    ]);
    fixture.change_profile(|profile| {
        profile.servers = [MediaServer::Kodi].into();
        profile.artwork.insert(ArtworkKind::Extrafanart);
        (profile.extra_fanart_count, profile.extra_fanart_min_width, profile.actor_images) = (2, 0, true);
    });
    let mut known = fixture.movie(library, "Heat");
    known.metadata.ids = vec![id(Provider::Tmdb, "1")];
    fixture.store().save_movies(&[known]).unwrap();
    let mut heat = movie("949", "Heat", 1995);
    let backdrop = |name: &str| picture(ArtworkKind::Fanart, &format!("https://images.test/{name}.jpg"));
    heat.artwork.extend(["a", "b", "c"].map(backdrop));
    heat.metadata.cast = ["Ada Marlow", "Tom Reed"].map(actor).into();
    fixture.world.add_movie(heat);
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);

    let preview = shown_is_done(&fixture, library, "Movies", |files| {
        let pick = fixture.app.apply_match(item, id(Provider::Tmdb, "949"), ScrapeOptions::default(), files);
        wait(pick).unwrap();
    });

    let shown = paths(&preview);
    let count = |path: &str, kind: FileChangeKind| {
        let change = (path.to_owned(), kind);
        shown.iter().filter(|shown| **shown == change).count()
    };
    assert_eq!(count("Heat (1995)/extrafanart/fanart1.jpg", FileChangeKind::Trashed), 1, "{shown:?}");
    assert_eq!(count("Heat (1995)/extrafanart/fanart1.jpg", FileChangeKind::New), 1);
    assert_eq!(count("Heat (1995)/extrafanart/fanart2.jpg", FileChangeKind::New), 1);
    assert_eq!(count("Heat (1995)/.actors/Tom_Reed.jpg", FileChangeKind::New), 1);
    assert!(shown.iter().all(|(path, _)| !path.contains("Ada")), "{shown:?}");
}

#[test]
fn a_smaller_image_has_the_name_that_was_shown() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video")]);
    fixture.change_profile(|profile| {
        profile.servers = [MediaServer::Kodi].into();
        profile.max_image_side = Some(30);
    });
    let mut heat = movie("949", "Heat", 1995);
    "https://images.test/poster.webp".clone_into(&mut heat.artwork[0].url);
    fixture.world.add_movie(heat);
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(40, 60).write_to(&mut bytes, image::ImageFormat::WebP).unwrap();
    let poster = DownloadedImage { bytes: bytes.into_inner(), kind: ImageKind::WebP, width: 40, height: 60 };
    fixture.world.add_image("https://images.test/poster.webp", poster);
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    let preview = shown_is_done(&fixture, library, "Movies", |files| {
        let pick = fixture.app.apply_match(item, id(Provider::Tmdb, "949"), ScrapeOptions::default(), files);
        wait(pick).unwrap();
    });
    assert!(paths(&preview).contains(&("Heat (1995)/Heat-poster.jpg".to_owned(), FileChangeKind::New)));
}

#[test]
fn a_matched_show_is_written_as_shown() {
    let fixture = common::fixture();
    for file in ["S01E01.mkv", "S01E02.mkv", "S01E02.nfo"] {
        fixture.write(&format!("Series/Dark (2017)/Season 01/Dark.{file}"), file);
    }
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let episodes = [(1, 1, "Secrets"), (1, 2, "Lies"), (1, 3, "Past and Present")];
    fixture.world.add_tvmaze_show(show(id(Provider::Tvmaze, "1"), "Dark", 2017, &episodes));
    let item = ItemRef::Show(wait(fixture.app.shows(None)).unwrap()[0].id);
    let preview = shown_is_done(&fixture, library, "Series", |files| {
        let pick = fixture.app.apply_match(item, id(Provider::Tvmaze, "1"), ScrapeOptions::default(), files);
        wait(pick).unwrap();
    });
    let shown = paths(&preview);
    assert!(shown.contains(&("Dark (2017)/tvshow.nfo".to_owned(), FileChangeKind::New)), "{shown:?}");
    assert!(shown.contains(&("Dark (2017)/Season 01/Dark.S01E02.nfo".to_owned(), FileChangeKind::Left)), "{shown:?}");
}

#[test]
fn a_renamed_set_with_its_folder_and_movies_is_written_as_shown() {
    let (fixture, library, set) = with_info_folder("Movies/Sets");
    fixture.world.add_set(scraped_set());
    let act = |files| {
        let pick = fixture.app.apply_match(
            ItemRef::MovieSet(set.id),
            id(Provider::Tmdb, "8091"),
            ScrapeOptions::default(),
            files,
        );
        wait(pick).unwrap();
    };
    shown_is_done(&fixture, library, "Movies", act);

    let before = wait(fixture.app.movie_sets()).unwrap().remove(0);
    let after = MovieSet { name: "Space".to_owned(), ..before.clone() };
    let preview = shown_is_done(&fixture, library, "Movies", |files| {
        wait(fixture.app.save_movie_set(before.clone(), after.clone(), files)).unwrap();
    });
    let folder = |name: &str| format!("Sets/{name}");
    let moved = (folder("Space"), FileChangeKind::Moved(folder("Alien Collection").into()));
    assert!(paths(&preview).contains(&moved), "{:?}", paths(&preview));

    // Only upper and lower case: on most volumes both names are the same folder.
    let before = wait(fixture.app.movie_sets()).unwrap().remove(0);
    let after = MovieSet { name: "SPACE".to_owned(), ..before.clone() };
    let preview = shown_is_done(&fixture, library, "Movies", |files| {
        let saved = wait(fixture.app.save_movie_set(before.clone(), after.clone(), files)).unwrap();
        assert_eq!(saved.problems, []);
    });
    let moved = (folder("SPACE"), FileChangeKind::Moved(folder("Space").into()));
    assert!(paths(&preview).contains(&moved), "{:?}", paths(&preview));

    shown_is_done(&fixture, library, "Movies", |files| {
        wait(fixture.app.remove_movie_set(set.id, files)).unwrap();
    });
}

#[test]
fn an_image_is_written_and_removed_as_shown() {
    let (fixture, library) = heat();
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    let act = |files| {
        let image = ImageChoice::Url("https://images.test/new.jpg".to_owned());
        wait(fixture.app.set_artwork(item, ArtworkKind::Poster, image, files)).unwrap();
    };
    shown_is_done(&fixture, library, "Movies", act);
    assert_eq!(fixture.world.downloads().len(), 1);
    let preview = shown_is_done(&fixture, library, "Movies", |files| {
        wait(fixture.app.remove_artwork(item, ArtworkKind::Poster, files)).unwrap();
    });
    assert!(paths(&preview).contains(&("Heat (1995)/poster.jpg".to_owned(), FileChangeKind::Trashed)));
}

#[test]
fn jobs_do_as_shown_too() {
    let (fixture, library) = movies_in(&[
        ("Heat (1995)/Heat.mkv", "video"),
        ("Up (2009)/Up.mkv", "other"),
        ("Up (2009)/Up.nfo", "<movie><ti"),
    ]);
    let items: Vec<ItemRef> = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    let up = vec![ItemRef::Movie(fixture.movie(library, "Up").id)];
    let changes = vec![
        BulkChange::Watched(true),
        BulkChange::Add(WordList::Tags, vec!["Crime".to_owned()]),
        BulkChange::Replace(WordList::Genres, vec!["Classic".to_owned()]),
        BulkChange::Certification(Some("12".to_owned())),
    ];
    let works = [
        (ItemWork::Change(changes), &items),
        (ItemWork::Nfo { replace_damaged: true }, &up),
        (ItemWork::Trash, &items),
    ];
    for (work, items) in works {
        shown_is_done(&fixture, library, "Movies", |files| {
            let items = items.clone();
            let errors = match (&files, work.clone()) {
                (Files::Preview(preview), work) => {
                    return wait(fixture.app.preview_work(library, items, work, preview.clone())).unwrap();
                }
                (_, ItemWork::Nfo { replace_damaged }) => {
                    fixture.finish(fixture.app.start_nfo_write(library, items, replace_damaged, files))
                }
                (_, ItemWork::Change(changes)) => {
                    let errors = fixture.finish(fixture.app.start_change(library, items, changes, files));
                    assert_eq!(errors, [("Up".to_owned(), ErrorCode::InvalidData)]);
                    return;
                }
                (_, ItemWork::Trash) => fixture.finish(fixture.app.start_trash(library, items, files)),
                (_, ItemWork::TrashVersion(_)) => unreachable!("see version_trash.rs"),
            };
            assert_eq!(errors, []);
        });
    }
    assert_eq!(fixture.files("Movies"), Vec::<String>::new());
}

#[test]
fn what_changed_since_the_preview_is_not_overwritten() {
    let (fixture, library) = heat();
    let (before, after) = retitled(&fixture, library);
    let save = |files| wait(fixture.app.save_movie(before.clone(), after.clone(), files));
    let preview = WritePreview::default();
    save(Files::Preview(preview.clone())).unwrap();

    let nfo = "<movie><title>Heat</title><mine>other</mine></movie>";
    fixture.write("Movies/Heat (1995)/Heat.nfo", nfo);
    assert!(matches!(save(Files::Shown(preview.clone())), Err(Error::FilesChanged)));
    assert_eq!(fixture.read("Movies/Heat (1995)/Heat.nfo"), nfo);
    assert_eq!(fixture.titles(library), ["Heat"], "the library is as it was");

    // The next preview shows the file as it is now.
    let preview = preview.again();
    save(Files::Preview(preview.clone())).unwrap();
    assert_eq!(preview.texts(&preview.changes()[0]).unwrap().0.as_deref(), Some(nfo));

    // The movie itself counts as well.
    let mut other = before.clone();
    other.metadata.plot = Some("Mine".to_owned());
    wait(fixture.app.save_movie(before.clone(), other, Files::AppOnly)).unwrap();
    assert!(matches!(save(Files::Shown(preview)), Err(Error::FilesChanged)));
    assert_eq!(fixture.read("Movies/Heat (1995)/Heat.nfo"), nfo);
}

#[test]
fn a_job_leaves_alone_what_changed_since_the_preview() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video"), ("Up (2009)/Up.mkv", "other")]);
    let items: Vec<ItemRef> = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    let preview = WritePreview::default();
    wait(fixture.app.preview_work(library, items.clone(), ItemWork::Trash, preview.clone())).unwrap();
    assert_eq!(preview.done(), 2);
    fixture.write("Movies/Up (2009)/notes.txt", "mine");

    let errors = fixture.finish(fixture.app.start_trash(library, items, Files::Shown(preview)));
    assert_eq!(errors, [("Up".to_owned(), ErrorCode::Changed)]);
    assert_eq!(fixture.files("Movies"), ["Up (2009)/Up.mkv", "Up (2009)/notes.txt"]);

    // Another try is about this one only, with a new preview.
    let job = fixture.app.jobs().last().unwrap().progress.id;
    let up = vec![ItemRef::Movie(fixture.movie(library, "Up").id)];
    assert_eq!(fixture.app.retry_of(job), Some(mm_app::Retry::Work(library, up, ItemWork::Trash)));
    assert_eq!(fixture.app.retry_job(job, Files::Write), None);
}

#[test]
fn a_preview_ends_when_nobody_wants_it() {
    let (fixture, library) = heat();
    let items = vec![ItemRef::Movie(fixture.movie(library, "Heat").id)];
    let look = |preview: &WritePreview| {
        wait(fixture.app.preview_work(library, items.clone(), ItemWork::Trash, preview.clone())).is_ok()
    };
    let preview = WritePreview::default();
    preview.cancel();
    assert!(!look(&preview) && preview.done() == 0);
    assert!(look(&WritePreview::default()));
    assert!(fixture.app.finish(std::time::Duration::from_secs(5)));
    assert!(!look(&WritePreview::default()), "the app ends");
}

#[test]
fn saving_in_the_app_only_writes_no_file() {
    let (fixture, library) = heat();
    fixture.world.add_movie(movie("949", "Heat", 1995));
    let files = tree(&fixture, "Movies");
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);

    let pick = fixture.app.apply_match(item, id(Provider::Tmdb, "949"), ScrapeOptions::default(), Files::AppOnly);
    wait(pick).unwrap();
    assert!(fixture.movie(library, "Heat").metadata.plot.is_some());
    let job = fixture.app.start_scrape(library, vec![item], ScrapeOptions::default(), Files::AppOnly);
    assert_eq!(fixture.finish(job), []);
    let (before, after) = retitled(&fixture, library);
    wait(fixture.app.save_movie(before, after, Files::AppOnly)).unwrap();
    let change = vec![BulkChange::Watched(true)];
    assert_eq!(fixture.finish(fixture.app.start_change(library, vec![item], change, Files::AppOnly)), []);

    let row = &fixture.movies(library)[0];
    assert_eq!((row.title.as_str(), row.watched), ("Heat!", true));
    assert_eq!(tree(&fixture, "Movies"), files);
    assert_eq!(fixture.world.downloads(), Vec::<String>::new());
}

#[test]
fn a_renamed_set_saved_in_the_app_only_keeps_its_folder() {
    let (fixture, library, set) = with_info_folder("Movies/Sets");
    let described = MovieSet { plot: Some("Mine".to_owned()), ..set.clone() };
    wait(fixture.app.save_movie_set(set.clone(), described, Files::Write)).unwrap();
    let item = ItemRef::MovieSet(set.id);
    let image = |kind| {
        let choice = ImageChoice::Url("https://images.test/new.jpg".to_owned());
        wait(fixture.app.set_artwork(item, kind, choice, Files::Write)).unwrap();
    };
    image(ArtworkKind::Poster);
    let set = wait(fixture.app.movie_sets()).unwrap().remove(0);
    let files = tree(&fixture, "Movies");
    let after = MovieSet { name: "Space".to_owned(), ..set.clone() };
    let saved = wait(fixture.app.save_movie_set(set, after, Files::AppOnly)).unwrap();
    assert_eq!((saved.item.name.as_str(), saved.problems), ("Space", Vec::new()));
    assert_eq!(fixture.movie(library, "Alien").metadata.set.unwrap().name, "Space");
    assert_eq!(tree(&fixture, "Movies"), files);

    // The next change that may write brings all files along.
    let before = wait(fixture.app.movie_sets()).unwrap().remove(0);
    let after = MovieSet { plot: Some("Ours".to_owned()), ..before.clone() };
    shown_is_done(&fixture, library, "Movies", |files| {
        let saved = wait(fixture.app.save_movie_set(before.clone(), after.clone(), files)).unwrap();
        assert_eq!(saved.problems, []);
    });
    assert!(!fixture.path("Movies/Sets/Alien Collection").exists());
    assert!(fixture.path("Movies/Sets/Space/poster.jpg").exists());

    // An image as well.
    let before = wait(fixture.app.movie_sets()).unwrap().remove(0);
    let after = MovieSet { name: "Orbit".to_owned(), ..before.clone() };
    wait(fixture.app.save_movie_set(before, after, Files::AppOnly)).unwrap();
    image(ArtworkKind::Fanart);
    assert!(!fixture.path("Movies/Sets/Space").exists());
    assert_eq!(fixture.files("Movies/Sets/Orbit").len(), 3);
}

#[test]
fn a_missing_folder_for_sets_does_not_matter_in_the_app_only() {
    let (fixture, library, set) = with_info_folder("Sets");
    fixture.world.add_set(scraped_set());
    std::fs::remove_dir_all(fixture.path("Sets")).unwrap();
    let after = MovieSet { plot: Some("Mine".to_owned()), ..set.clone() };
    assert_eq!(wait(fixture.app.save_movie_set(set.clone(), after, Files::AppOnly)).unwrap().problems, []);
    let options = ScrapeOptions::for_set_lists();
    let job = fixture.app.start_scrape(library, vec![ItemRef::MovieSet(set.id)], options, Files::AppOnly);
    assert_eq!(fixture.finish(job), []);
}

#[test]
fn a_change_that_writes_nothing_has_an_empty_preview() {
    let (fixture, library) = heat();
    let mut settings = wait(fixture.app.settings()).unwrap();
    settings.default_profile.write_nfo = false;
    wait(fixture.app.save_settings(settings)).unwrap();
    let (before, after) = retitled(&fixture, library);
    let preview = WritePreview::default();
    wait(fixture.app.save_movie(before.clone(), after.clone(), Files::Preview(preview.clone()))).unwrap();
    assert!(preview.is_empty() && preview.changes().is_empty());
    wait(fixture.app.save_movie(before, after, Files::Shown(preview))).unwrap();
    assert_eq!(fixture.titles(library), ["Heat!"]);

    // The question for a retry knows what is about to happen.
    let errors = scrape(&fixture, library, "Heat!");
    assert_eq!(errors.len(), 1, "no provider knows it");
    let job = fixture.app.jobs().last().unwrap().progress.id;
    assert_eq!(fixture.app.retry_of(job), Some(mm_app::Retry::Match(library, 1)));
}

#[test]
fn a_preview_of_a_match_asks_the_sources_and_changes_nothing() {
    let (fixture, library) = movies_in(&[("heat.1995.mkv", "a"), ("up.2009.mkv", "b"), ("nobody.knows.mkv", "c")]);
    for (id, title, year) in [("949", "Heat", 1995), ("14160", "Up", 2009)] {
        let mut found = movie(id, title, year);
        found.artwork = vec![picture(ArtworkKind::Poster, &format!("https://images.test/{id}.jpg"))];
        fixture.world.add_movie(found);
    }
    let (files, items) = (tree(&fixture, "Movies"), knowledge(&fixture, library));
    let all: Vec<_> = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    let preview = WritePreview::default();
    let options = ScrapeOptions::default();
    let job = fixture.app.start_scrape(library, all.clone(), options.clone(), Files::Preview(preview.clone()));
    let errors = fixture.finish(job);
    assert_eq!(errors.iter().map(|(_, code)| *code).collect::<Vec<_>>(), [ErrorCode::NoMatch]);
    assert_eq!((tree(&fixture, "Movies"), knowledge(&fixture, library)), (files.clone(), items));
    assert_eq!(fixture.world.downloads(), Vec::<String>::new());

    let new = |preview: &WritePreview| {
        let new = preview.changes().into_iter().filter(|change| change.kind == FileChangeKind::New);
        let mut new: Vec<_> = new.map(|change| change.path).collect();
        new.sort();
        new
    };
    fixture.finish(fixture.app.start_scrape(library, all, options, Files::Write));
    let now = tree(&fixture, "Movies");
    assert_eq!(new(&preview), now.into_keys().filter(|path| !files.contains_key(path)).collect::<Vec<_>>());
}
