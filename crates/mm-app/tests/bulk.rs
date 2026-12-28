//! Changing the words of many titles at once, and the facts of titles for an exported list.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::{Fixture, fixture, movies_in, wait};
use mm_app::{BulkChange, Files, ItemWork, WordList, WritePreview};
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockableField;

const HEAT: &str = "<movie><title>Heat</title><mpaa>US:R</mpaa><genre>Crime</genre><genre>Drama</genre>\
                    <studio>Forward Pass</studio><studio>Regency</studio><tmdbid>949</tmdbid></movie>";
const UP: &str = "<movie><title>Up</title><genre>Animation</genre><studio>Pixar</studio>\
                  <studio>Regency</studio></movie>";

fn two_movies() -> (Fixture, LibraryId, Vec<ItemRef>) {
    let (fixture, library) = movies_in(&[
        ("Heat (1995)/Heat.mkv", "video"),
        ("Heat (1995)/Heat.nfo", HEAT),
        ("Up (2009)/Up.mkv", "other"),
        ("Up (2009)/Up.nfo", UP),
    ]);
    let items = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    (fixture, library, items)
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn words_are_added_removed_and_replaced_and_only_changed_fields_are_locked() {
    let (fixture, library, items) = two_movies();
    let studios = [("Forward Pass", 1), ("Pixar", 1), ("Regency", 2)].map(|(name, count)| (name.to_owned(), count));
    assert_eq!(wait(fixture.app.studios(items.clone())).unwrap(), studios);
    let change = |changes| fixture.finish(fixture.app.start_change(library, items.clone(), changes, Files::Write));

    let changes = vec![
        BulkChange::Add(WordList::Genres, words(&["drama", " Family "])),
        BulkChange::Remove(WordList::Studios, words(&["pixar", "Regency"])),
    ];
    assert_eq!(change(changes), []);

    let (heat, up) = (fixture.movie(library, "Heat"), fixture.movie(library, "Up"));
    assert_eq!(heat.metadata.genres, ["Crime", "drama", "Family"], "a word is not added twice, but respelled");
    assert_eq!(up.metadata.genres, ["Animation", "drama", "Family"]);
    assert_eq!((heat.metadata.studios, up.metadata.studios), (words(&["Forward Pass"]), Vec::new()));
    assert_eq!(heat.locked.fields, [LockableField::Genres, LockableField::Studios].into());
    assert!(fixture.read("Movies/Heat (1995)/Heat.nfo").contains("<genre>Family</genre>"));

    // The user may change what a lock protects from matching, and it stays locked.
    assert_eq!(change(vec![BulkChange::Replace(WordList::Genres, words(&["Classic"]))]), []);
    assert_eq!(change(vec![BulkChange::Certification(Some("12".to_owned()))]), []);
    let (heat, up) = (fixture.movie(library, "Heat"), fixture.movie(library, "Up"));
    assert_eq!((&heat.metadata.genres, &up.metadata.genres), (&words(&["Classic"]), &words(&["Classic"])));
    assert!(heat.locked.fields.contains(&LockableField::Genres));
    let certification = heat.metadata.certification.unwrap();
    assert_eq!((certification.country.as_deref(), certification.value.as_str()), (Some("US"), "12"));
    assert!(up.locked.fields.contains(&LockableField::Certification));

    assert_eq!(change(vec![BulkChange::Certification(None), BulkChange::Remove(WordList::Tags, words(&["x"]))]), []);
    let heat = fixture.movie(library, "Heat");
    assert_eq!(heat.metadata.certification, None);
    assert!(!heat.locked.fields.contains(&LockableField::Tags), "nothing changed there");
}

#[test]
fn a_respelled_word_keeps_its_place_and_is_never_removed() {
    let (fixture, library, items) = two_movies();
    let (add, remove) = (
        BulkChange::Add(WordList::Genres, words(&["CRIME", "animation"])),
        BulkChange::Remove(WordList::Genres, words(&["Crime", "Animation"])),
    );
    for changes in [vec![add.clone(), remove.clone()], vec![remove, add]] {
        let restore = vec![BulkChange::Add(WordList::Genres, words(&["Crime", "Animation"]))];
        fixture.finish(fixture.app.start_change(library, items.clone(), restore, Files::Write));
        assert_eq!(fixture.finish(fixture.app.start_change(library, items.clone(), changes, Files::Write)), []);
        assert_eq!(fixture.movie(library, "Heat").metadata.genres, ["CRIME", "Drama", "animation"]);
        assert_eq!(fixture.movie(library, "Up").metadata.genres, ["animation", "CRIME"]);
    }
    assert!(fixture.read("Movies/Heat (1995)/Heat.nfo").contains("<genre>CRIME</genre>"));
}

#[test]
fn without_the_setting_nothing_is_locked() {
    let (fixture, library, items) = two_movies();
    let mut settings = wait(fixture.app.settings()).unwrap();
    settings.lock_edited_fields = false;
    wait(fixture.app.save_settings(settings)).unwrap();
    let changes = vec![BulkChange::Add(WordList::Genres, words(&["Family"]))];
    fixture.finish(fixture.app.start_change(library, items, changes, Files::Write));
    assert_eq!(fixture.movie(library, "Up").locked.fields.len(), 0);
}

#[test]
fn words_changed_in_the_app_only_leave_the_files_and_the_preview_tells_what_happens() {
    let (fixture, library, items) = two_movies();
    let changes = vec![BulkChange::Replace(WordList::Genres, words(&["Classic"]))];
    let preview = WritePreview::default();
    let work = ItemWork::Change(changes.clone());
    wait(fixture.app.preview_work(library, items.clone(), work, preview.clone())).unwrap();
    assert_eq!(preview.changes().len(), 2);
    assert_eq!(fixture.movie(library, "Heat").metadata.genres, ["Crime", "Drama"], "a preview changes nothing");

    let job = fixture.app.start_change(library, items.clone(), changes.clone(), Files::AppOnly);
    assert_eq!(fixture.finish(job), []);
    assert_eq!(fixture.movie(library, "Heat").metadata.genres, ["Classic"]);
    assert_eq!(fixture.read("Movies/Heat (1995)/Heat.nfo"), HEAT);
}

#[test]
fn a_show_takes_genres_and_its_episodes_only_tags() {
    let fixture = fixture();
    fixture.write("Series/Dark/Season 1/Dark.S01E01.mkv", "video");
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let show = wait(fixture.app.shows(Some(library))).unwrap()[0].id;
    let episode = wait(fixture.app.episodes(show)).unwrap()[0].id;
    let changes =
        vec![BulkChange::Add(WordList::Genres, words(&["Mystery"])), BulkChange::Add(WordList::Tags, words(&["Seen"]))];
    let start = |items| fixture.app.start_change(library, items, changes.clone(), Files::Write);

    assert_eq!(fixture.finish(start(vec![ItemRef::Episode(episode)])), []);
    assert_eq!(wait(fixture.app.show(show)).unwrap().unwrap().show.metadata.genres, Vec::<String>::new());
    assert_eq!(wait(fixture.app.episode(episode)).unwrap().unwrap().metadata.tags, ["Seen"]);
    assert_eq!(fixture.finish(start(vec![ItemRef::Show(show)])), []);
    assert_eq!(wait(fixture.app.show(show)).unwrap().unwrap().show.metadata.genres, ["Mystery"]);

    let listed = wait(fixture.app.listed_titles(library, vec![ItemRef::Show(show)])).unwrap().remove(0);
    assert_eq!((listed.kind, listed.episodes, listed.watched), ("show", Some(1), false));
    assert_eq!(listed.path, Some(fixture.path("Series/Dark")));
}

#[test]
fn a_list_keeps_its_order_and_replaces_a_file_as_a_whole() {
    let (fixture, library, mut items) = two_movies();
    items.reverse();
    items.insert(1, ItemRef::Movie(mm_domain::ids::MovieId(99)));
    let listed = wait(fixture.app.listed_titles(library, items)).unwrap();
    let titles: Vec<_> = listed.iter().map(|title| title.title.as_str()).collect();
    assert_eq!(titles, ["Up", "Heat"], "what is gone is left out");
    assert_eq!((listed[1].tmdb.as_deref(), listed[1].size_bytes), (Some("949"), Some(5)));
    assert_eq!(listed[1].path, Some(fixture.path("Movies/Heat (1995)/Heat.mkv")));

    fixture.write("out/list.csv", "a longer text that was there before");
    wait(fixture.app.write_list(fixture.path("out/list.csv"), b"new".to_vec())).unwrap();
    assert_eq!((fixture.read("out/list.csv").as_str(), fixture.files("out")), ("new", vec!["list.csv".to_owned()]));
    assert!(wait(fixture.app.write_list(fixture.path("nowhere/list.csv"), Vec::new())).is_err());
}
