//! The page of a movie, its form, and the form for several titles.

use std::fs;
use std::path::Path;

use gpui_kit::{App, Entity, Modifiers, TestAppContext, VisualTestContext, Window, point, px};
use mm_app::{BulkChange, WordList};
use mm_domain::ids::{ItemRef, LibraryId, MovieId, RootId};
use mm_domain::library::{Library, LibraryKind, LibraryRoot};
use mm_domain::locks::LockableField;
use mm_domain::movies::Movie;

use super::harness::{ask_before_writing, start, start_real, wait};
use crate::app::arrange::{Filter, arrange};
use crate::app::backend::{Backend, has_ended};
use crate::app::commands::{Command, obstacle, other_kind, run};
use crate::app::criteria::Criterion;
use crate::app::library_data::LibraryData;
use crate::app::library_look::Order;
use crate::app::route::Route;
use crate::app::title::{Gap, Title};
use crate::ui::shell::Workspace;
use crate::ui::widgets::ask_to_remove;

pub fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not there"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

pub fn route(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Route {
    workspace.read_with(cx, |workspace, _| workspace.route().clone())
}

pub fn go(workspace: &Entity<Workspace>, route: Route, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |workspace, window, cx| workspace.go(route, window, cx));
    cx.run_until_parked();
}

/// A library of movies with these names, in `folder`.
pub fn real_library<'a>(
    folder: &Path,
    names: &[&str],
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, LibraryId, &'a mut VisualTestContext) {
    let (workspace, cx) = start_real(&folder.join("data"), cx);
    let id = add_library(folder, names, cx);
    (workspace, id, cx)
}

/// Adds the library to the app that runs, and waits for its titles.
pub fn add_library(folder: &Path, names: &[&str], cx: &mut VisualTestContext) -> LibraryId {
    let films = folder.join("Films");
    for name in names {
        fs::create_dir_all(films.join(name)).unwrap();
        fs::write(films.join(name).join(format!("{name}.mkv")), b"not a video").unwrap();
    }
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let library = Library {
        id: LibraryId::NEW,
        name: "Films".to_owned(),
        kind: LibraryKind::Movies,
        color: "red".to_owned(),
        icon: "film".to_owned(),
        roots: vec![LibraryRoot { id: RootId::NEW, path: films }],
        metadata_language: "en".to_owned(),
        set_info_folder: None,
        profile: None,
        rename_profile: None,
    };
    let id = cx.foreground_executor.block_test(app.save_library(library)).unwrap();
    app.start_scan(id);
    let count = names.len();
    wait(cx, "the movies are there", move |_, cx| titles(id, cx).len() == count);
    id
}

pub fn titles(library: LibraryId, cx: &App) -> Vec<Title> {
    LibraryData::global(cx).shelf(library).map_or_default(|shelf| shelf.titles.to_vec())
}

pub fn movie_named(library: LibraryId, name: &str, cx: &mut VisualTestContext) -> MovieId {
    let titles = cx.update(|_, cx| titles(library, cx));
    match titles.iter().find(|title| title.name() == name).map(Title::item) {
        Some(ItemRef::Movie(id)) => id,
        _ => panic!("no movie {name}"),
    }
}

pub fn stored(id: MovieId, cx: &mut VisualTestContext) -> Movie {
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    cx.foreground_executor.block_test(app.movie(id)).unwrap().unwrap()
}

#[gpui_kit::test]
fn arrows_go_through_the_library_and_escape_returns_to_it(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    let home = route(&workspace, cx);
    let first = crate::app::demo::link::Link::parse("movie/movies-9").route;
    go(&workspace, first.clone(), cx);
    assert!(cx.debug_bounds("tech").is_some());

    cx.simulate_keystrokes("right");
    let next = route(&workspace, cx);
    assert!(matches!(next, Route::Movie(_)) && next != first);
    cx.simulate_keystrokes("left");
    assert_eq!(route(&workspace, cx), first);

    cx.simulate_keystrokes("e");
    assert!(matches!(route(&workspace, cx), Route::Edit(_)));
    cx.simulate_keystrokes("escape");
    assert_eq!(route(&workspace, cx), first, "nothing was changed, so nothing is asked");
    cx.simulate_keystrokes("escape");
    assert_eq!(route(&workspace, cx), home);
}

#[gpui_kit::test]
fn changes_are_not_lost_without_a_question(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    go(&workspace, crate::app::demo::link::Link::parse("edit/movies-9").route, cx);
    cx.simulate_input("New ");
    cx.simulate_keystrokes("cmd-1");
    cx.run_until_parked();
    assert!(matches!(route(&workspace, cx), Route::Edit(_)));
    click("PushButton keep", cx);
    assert!(matches!(route(&workspace, cx), Route::Edit(_)));

    cx.simulate_keystrokes("cmd-w");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1, "closing the window asks as well");
    click("PushButton keep", cx);

    cx.simulate_keystrokes("cmd-1");
    cx.run_until_parked();
    click("PushButton discard", cx);
    assert!(matches!(route(&workspace, cx), Route::Library { .. }));
}

#[gpui_kit::test]
fn an_edited_movie_is_checked_saved_and_locked(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = real_library(temp.path(), &["Salt Road (1998)"], cx);
    let id = movie_named(library, "Salt Road", cx);
    go(&workspace, Route::Movie(id), cx);
    wait(cx, "the movie is loaded", |_, _| true);
    cx.simulate_keystrokes("e");
    wait_for("field-title", cx);

    cx.simulate_keystrokes("cmd-a backspace");
    cx.run_until_parked();
    assert!(cx.debug_bounds("problem-title").is_some(), "a movie needs a title");
    cx.simulate_keystrokes("cmd-s");
    cx.run_until_parked();
    assert!(matches!(route(&workspace, cx), Route::Edit(_)));

    cx.simulate_input("The Salt Road");
    click("field-genres", cx);
    cx.simulate_input("Drama, Western");
    cx.simulate_keystrokes("enter cmd-s");
    wait(cx, "the new title is on the shelf", move |_, cx| {
        titles(library, cx).iter().any(|title| title.name() == "The Salt Road")
    });
    assert_eq!(route(&workspace, cx), Route::Movie(id));
    let movie = stored(id, cx);
    assert_eq!(movie.metadata.genres, ["Drama", "Western"]);
    assert_eq!(movie.metadata.year, Some(1998), "what was not touched stays");
    let locked = [LockableField::Title, LockableField::Genres];
    assert_eq!(movie.locked.fields, locked.into());

    // Unlocked by hand, a field stays unlocked.
    cx.simulate_keystrokes("e");
    wait_for("lock-title", cx);
    click("lock-title", cx);
    cx.simulate_keystrokes("cmd-s");
    wait(cx, "saved", |_, _| true);
    let workspace = workspace.clone();
    wait(cx, "back on the page", move |_, cx| *workspace.read(cx).route() == Route::Movie(id));
    assert_eq!(stored(id, cx).locked.fields, [LockableField::Genres].into());
}

#[gpui_kit::test]
fn several_movies_change_together(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = real_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    let watched = Command::Change(library, Vec::new(), vec![BulkChange::Watched(true)]);
    assert_eq!(cx.update(|_, cx| obstacle(&watched, library, cx)), None);

    go(&workspace, Route::library(library), cx);
    cx.simulate_keystrokes("cmd-a");
    let items: Vec<ItemRef> = cx.update(|_, cx| titles(library, cx).iter().map(Title::item).collect());
    go(&workspace, Route::EditMany(library, items.into()), cx);
    wait_for("field-tags", cx);
    cx.simulate_input("Seaside");
    cx.simulate_keystrokes("cmd-s");
    wait(cx, "both have the tag", move |_, cx| titles(library, cx).iter().all(|title| title.tags() == ["Seaside"]));
    assert!(matches!(route(&workspace, cx), Route::Library { .. }));

    // One has a studio and a genre of its own: the form shows what both have, and the rest stays.
    let item = |name: &str, cx: &mut VisualTestContext| ItemRef::Movie(movie_named(library, name, cx));
    let (salt, tin) = (item("Salt Road", cx), item("Tin Moon", cx));
    let own = vec![BulkChange::Add(WordList::Genres, vec!["Drama".to_owned()])];
    cx.update(|window, cx| run(Command::Change(library, vec![salt], own), window, cx));
    wait(cx, "one genre", move |_, cx| titles(library, cx).iter().any(|title| title.genres() == ["Drama"]));
    go(&workspace, Route::EditMany(library, vec![salt, tin].into()), cx);
    wait_for("field-genres", cx);
    click("field-genres", cx);
    cx.simulate_input("Western");
    cx.simulate_keystrokes("cmd-s");
    wait(cx, "both have the genre", move |_, cx| {
        titles(library, cx).iter().all(|title| title.genres().contains(&"Western".to_owned()))
    });
    let genres = cx.update(|_, cx| titles(library, cx).iter().map(|title| title.genres().len()).sum::<usize>());
    assert_eq!(genres, 3, "Drama is still there");
}

#[gpui_kit::test]
fn a_bulk_edit_respells_a_word_and_removes_what_only_some_have(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = real_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    let [salt, tin] = ["Salt Road", "Tin Moon"].map(|name| ItemRef::Movie(movie_named(library, name, cx)));
    let genres = |cx: &App| {
        let mut genres: Vec<_> = titles(library, cx).iter().map(|title| title.genres().join(" ")).collect();
        genres.sort();
        genres
    };
    let add = |items, words: &[&str], cx: &mut VisualTestContext| {
        let words = words.iter().map(|word| (*word).to_owned()).collect();
        let change = vec![BulkChange::Add(WordList::Genres, words)];
        cx.update(|window, cx| run(Command::Change(library, items, change), window, cx));
    };
    add(vec![salt, tin], &["drama", "Crime"], cx);
    wait(cx, "two genres", move |_, cx| genres(cx) == ["drama Crime", "drama Crime"]);
    add(vec![salt], &["Noir"], cx);
    wait(cx, "one more", move |_, cx| genres(cx) == ["drama Crime", "drama Crime Noir"]);

    // By name: Crime, drama. The one that only one movie has is offered.
    go(&workspace, Route::EditMany(library, vec![salt, tin].into()), cx);
    wait_for("field-gone_genres", cx);
    assert!(cx.debug_bounds("field-only_tags").is_none(), "there are no other tags");
    click("field.genres-entry-1", cx);
    cx.simulate_input("Drama");
    cx.simulate_keystrokes("enter");
    click("PushButton suggestion-0", cx);
    cx.simulate_keystrokes("cmd-s");
    wait(cx, "respelled in its place", move |_, cx| genres(cx) == ["Drama Crime", "Drama Crime"]);

    // Whoever leaves no genre hears about it at the switch and in the question.
    add(vec![salt], &["Noir"], cx);
    wait(cx, "one more", move |_, cx| genres(cx) == ["Drama Crime", "Drama Crime Noir"]);
    ask_before_writing(true, cx);
    go(&workspace, Route::EditMany(library, vec![salt, tin].into()), cx);
    wait_for("field-only_genres", cx);
    click("only_genres-1", cx);
    assert!(cx.debug_bounds("problem-only_genres").is_none(), "two stay");
    click("field.genres-entry-1", cx);
    click("field.genres-entry-0", cx);
    assert!(cx.debug_bounds("problem-only_genres").is_some());
    cx.simulate_keystrokes("cmd-s");
    wait_for("confirm-text", cx);
    assert_eq!(cx.update(|_, cx| genres(cx)), ["Drama Crime", "Drama Crime Noir"]);
}

#[gpui_kit::test]
fn a_hidden_movie_shows_only_to_who_asks_for_it(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = real_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    let shown = |criteria: Vec<Criterion>, cx: &mut VisualTestContext| {
        let filter = Filter { criteria, ..Filter::default() };
        cx.update(|_, cx| arrange(&titles(library, cx), &filter, Order::default()).shown.len())
    };
    let count = move |cx: &App| LibraryData::global(cx).shelf(library).unwrap().count();
    go(&workspace, Route::Movie(movie_named(library, "Salt Road", cx)), cx);

    // Removed, it would be back after the next scan. The question says so and offers more.
    let item = ItemRef::Movie(movie_named(library, "Salt Road", cx));
    cx.update(|window, cx| {
        let hide = move |window: &mut Window, cx: &mut App| run(Command::Hide(vec![item], true), window, cx);
        ask_to_remove("Remove?", |_, _| panic!("not chosen"), hide, window, cx);
    });
    cx.run_until_parked();
    click("PushButton hide", cx);
    wait(cx, "one is hidden", move |_, cx| count(cx) == 1);
    assert_eq!((shown(Vec::new(), cx), shown(vec![Criterion::Hidden], cx)), (1, 1));
    let gaps = cx.update(|_, cx| titles(library, cx).iter().filter(|title| title.has(Gap::Match)).count());
    assert_eq!(gaps, 1);

    cx.update(|window, cx| run(Command::Hide(vec![item], false), window, cx));
    wait(cx, "both are there again", move |_, cx| count(cx) == 2);
}

/// Clicks the main button of a question.
fn agree(cx: &mut VisualTestContext) {
    wait_for("dialog-0", cx);
    let question = cx.debug_bounds("dialog-0").unwrap();
    cx.simulate_click(question.bottom_right() - point(px(60.), px(35.)), Modifiers::none());
}

#[gpui_kit::test]
fn a_title_of_a_mixed_library_can_be_made_the_other_kind(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = real_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    let item = ItemRef::Movie(movie_named(library, "Tin Moon", cx));
    let kind = |item, cx: &mut VisualTestContext| cx.update(|_, cx| other_kind(library, &[item], cx));
    assert_eq!(kind(item, cx), None, "there are only movies");
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let mut stored = cx.update(|_, cx| LibraryData::global(cx).library(library).cloned()).unwrap();
    stored.kind = LibraryKind::Mixed;
    cx.foreground_executor.block_test(app.save_library(stored)).unwrap();
    wait(cx, "it is mixed", move |_, cx| other_kind(library, &[item], cx) == Some(LibraryKind::Tv));

    go(&workspace, Route::Movie(movie_named(library, "Tin Moon", cx)), cx);
    let show = |cx: &App| titles(library, cx).iter().map(Title::item).find(|item| item.is_of_show());
    cx.update(|window, cx| run(Command::ChangeKind(library, vec![item]), window, cx));
    wait_for("dialog-0", cx);
    assert_eq!(cx.update(|_, cx| show(cx)), None, "asks first");
    agree(cx);
    wait(cx, "it is a series", move |_, cx| show(cx).is_some() && titles(library, cx).len() == 2);

    let show = cx.update(|_, cx| show(cx)).unwrap();
    assert_eq!(kind(show, cx), Some(LibraryKind::Movies));
    cx.update(|window, cx| run(Command::ChangeKind(library, vec![show]), window, cx));
    agree(cx);
    wait(cx, "it is a movie again", move |_, cx| {
        titles(library, cx).iter().filter(|title| !title.item().is_of_show()).count() == 2
    });
}

/// The job that reads the video details starts by itself, and its entry and message move others.
pub fn wait_for_video_details(cx: &mut VisualTestContext) {
    wait(cx, "the video details are read", |_, cx| {
        let mut jobs = LibraryData::global(cx).jobs().iter();
        jobs.any(|job| job.progress.kind == mm_domain::jobs::JobKind::Probe && has_ended(job))
    });
}

pub fn wait_for(selector: &'static str, cx: &mut VisualTestContext) {
    for _ in 0..500 {
        cx.run_until_parked();
        if cx.debug_bounds(selector).is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("{selector} never came");
}
