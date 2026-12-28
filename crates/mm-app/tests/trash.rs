//! What goes to the trash, and what must not.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::{Fixture, movies_in};
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::ErrorCode;

fn trash(fixture: &Fixture, library: LibraryId, titles: &[&str]) -> Vec<(String, ErrorCode)> {
    let items = titles.iter().map(|title| ItemRef::Movie(fixture.movie(library, title).id)).collect();
    fixture.finish(fixture.app.start_trash(library, items))
}

#[test]
fn trash_takes_the_folder_only_when_nothing_else_is_in_it() {
    let (fixture, library) = movies_in(&[
        ("Heat (1995)/Heat.mkv", "video"),
        ("Heat (1995)/poster.jpg", "p"),
        ("Alone.mkv", "a"),
        ("Alone.nfo", "<movie><title>Alone</title></movie>"),
        ("Two.mkv", "bb"),
    ]);
    assert_eq!(trash(&fixture, library, &["Heat", "Alone"]), []);
    assert_eq!(fixture.world.trash(), ["Alone.mkv", "Alone.nfo", "Heat (1995)"]);
    assert_eq!(
        (fixture.files("Movies"), fixture.titles(library)),
        (vec!["Two.mkv".to_owned()], vec!["Two".to_owned()])
    );
}

#[test]
fn all_parts_of_a_movie_go() {
    let (fixture, library) = movies_in(&[
        ("A-H/Heat (1995) CD1/Heat CD1.avi", "one"),
        ("A-H/Heat (1995) CD2/Heat CD2.avi", "two"),
        ("A-H/Up (2009)/Up.mkv", "other"),
    ]);
    assert_eq!(trash(&fixture, library, &["Heat"]), []);
    assert_eq!(fixture.world.trash(), ["Heat (1995) CD1", "Heat (1995) CD2"]);
    assert_eq!(fixture.files("Movies"), ["A-H/Up (2009)/Up.mkv"]);
}

#[test]
fn what_the_library_does_not_know_stays_and_is_reported() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video"), ("Heat (1995)/poster.jpg", "p")]);
    // Copied there since the last scan.
    fixture.write("Movies/Heat (1995)/more/Another film.mkv", "precious");
    fixture.write("Movies/Heat (1995)/.DS_Store", "junk");

    assert_eq!(trash(&fixture, library, &["Heat"]), [("Heat (1995)".to_owned(), ErrorCode::OthersLeft)]);

    assert_eq!(fixture.world.trash(), ["Heat.mkv", "poster.jpg"]);
    assert_eq!(fixture.files("Movies/Heat (1995)"), [".DS_Store", "more/Another film.mkv"]);
    assert_eq!(fixture.titles(library), Vec::<String>::new());
}
