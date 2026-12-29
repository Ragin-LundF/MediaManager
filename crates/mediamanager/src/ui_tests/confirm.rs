//! The question before files in media folders change: every way to it, and what each answer does.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;

use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use mm_app::BulkChange;
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, LibraryId, MovieId, MovieSetId};
use mm_domain::jobs::JobKind;
use mm_domain::locks::LockedFields;
use mm_domain::movies::MovieSet;

use super::harness::{ask_before_writing, start, wait};
use super::movie::{click, go, movie_named, route, stored, titles, wait_for};
use super::providers::matching_library;
use super::tv::{real_show, rows};
use crate::app::actions::{ShowRename, ToggleActivity};
use crate::app::backend::{Backend, has_ended};
use crate::app::commands::{Command, match_writes, run};
use crate::app::i18n::t;
use crate::app::library_data::{Job, LibraryData};
use crate::app::route::Route;
use crate::app::settings_model::SettingsModel;
use crate::app::title::{Gap, Title};
use crate::ui::shell::Workspace;

const WRITE: &str = "PushButton confirm-write";

/// All files below `folder` with their content.
fn files(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push((path.clone(), fs::read(path).unwrap()));
        }
    }
    found.sort();
    found
}

/// Lets a dialog slide away.
pub fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
}

pub fn is_there(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(selector).is_some()
}

/// The question comes, and Escape leaves everything as it was.
#[track_caller]
fn asks_and_cancels(what: &str, folder: &Path, act: impl FnOnce(&mut VisualTestContext), cx: &mut VisualTestContext) {
    let before = files(folder);
    act(cx);
    wait_for(WRITE, cx);
    assert_eq!(files(folder), before, "{what}: written before the answer");
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(!is_there(WRITE, cx), "{what}: the question stays");
    assert_eq!(files(folder), before, "{what}: written although cancelled");
}

fn command(command: Command) -> impl FnOnce(&mut VisualTestContext) {
    move |cx| cx.update(|window, cx| run(command, window, cx))
}

fn asking_library<'a>(
    folder: &Path,
    names: &[&str],
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, LibraryId, &'a mut VisualTestContext) {
    let (workspace, library, _, cx) = matching_library(folder, names, cx);
    ask_before_writing(true, cx);
    (workspace, library, cx)
}

/// Opens the form of a movie and saves another title.
fn retitle(workspace: &Entity<Workspace>, id: MovieId, title: &str, cx: &mut VisualTestContext) {
    go(workspace, Route::Movie(id), cx);
    go(workspace, Route::Edit(ItemRef::Movie(id)), cx);
    wait_for("field-title", cx);
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input(title);
    cx.simulate_keystrokes("cmd-s");
}

#[gpui_kit::test]
fn an_edit_waits_for_the_answer_and_keeps_the_input(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = asking_library(temp.path(), &["Salt Road (1998)"], cx);
    let (id, films) = (movie_named(library, "Salt Road", cx), temp.path().join("Films"));
    let nfo = films.join("Salt Road (1998)/Salt Road (1998).nfo");
    asks_and_cancels("edit", &films, |cx| retitle(&workspace, id, "The Salt Road", cx), cx);
    assert_eq!(route(&workspace, cx), Route::Edit(ItemRef::Movie(id)));
    assert_eq!(stored(id, cx).metadata.title, "Salt Road");

    // The input is still there.
    cx.simulate_keystrokes("cmd-s");
    wait_for(WRITE, cx);
    assert!(!is_there("confirm-changes", cx), "closed at first");
    click("PushButton confirm-show", cx);
    wait_for("confirm-changes", cx);
    click("PushButton confirm-app-only", cx);
    let shown = workspace.clone();
    wait(cx, "back on the movie", move |_, cx| *shown.read(cx).route() == Route::Movie(id));
    assert_eq!(stored(id, cx).metadata.title, "The Salt Road");
    assert!(!nfo.exists());

    cx.update(|window, cx| run(Command::WriteNfo(library, vec![ItemRef::Movie(id)]), window, cx));
    wait_for(WRITE, cx);
    cx.simulate_keystrokes("enter");
    wait(cx, "written", |_, _| nfo.exists());
    assert!(fs::read_to_string(&nfo).unwrap().contains("<title>The Salt Road</title>"));
}

#[gpui_kit::test]
fn a_file_that_changed_since_is_not_overwritten_but_shown_again(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = asking_library(temp.path(), &["Salt Road (1998)"], cx);
    let id = movie_named(library, "Salt Road", cx);
    let nfo = temp.path().join("Films/Salt Road (1998)/Salt Road (1998).nfo");
    retitle(&workspace, id, "The Salt Road", cx);
    wait_for(WRITE, cx);
    let other = "<movie><title>From elsewhere</title><mine>stays</mine></movie>";
    fs::write(&nfo, other).unwrap();
    cx.simulate_keystrokes("enter");
    wait_for("confirm-changed", cx);
    assert_eq!(fs::read_to_string(&nfo).unwrap(), other);
    assert_eq!(stored(id, cx).metadata.title, "Salt Road");
    settle(cx);
    cx.simulate_keystrokes("enter");
    wait(cx, "written now", |_, _| fs::read_to_string(&nfo).unwrap().contains("The Salt Road"));
}

#[gpui_kit::test]
fn a_picked_match_and_its_undo_ask(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = asking_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    let films = temp.path().join("Films");
    let nfo = films.join("Salt Road (1998)/Salt Road (1998).nfo");
    go(&workspace, Route::Match(library, None), cx);
    wait_for("PushButton one-by-one", cx);
    assert!(is_there("match-writes", cx) && is_there("PushButton match-app-only", cx));
    click("PushButton one-by-one", cx);
    settle(cx);
    wait_for("candidate-1", cx);
    asks_and_cancels("match", &films, |cx| cx.simulate_keystrokes("1"), cx);
    assert!(is_there("match-at-0", cx), "still the same file");

    cx.simulate_keystrokes("1");
    wait_for(WRITE, cx);
    cx.simulate_keystrokes("enter");
    wait_for("match-at-1", cx);
    let posters = ["poster.jpg", "Salt Road (1998)-poster.jpg"].map(|name| nfo.with_file_name(name));
    wait(cx, "written after a moment", |_, _| nfo.exists() && posters.iter().all(|poster| poster.exists()));
    settle(cx);

    asks_and_cancels("undo of a match", &films, |cx| cx.simulate_keystrokes("z"), cx);
    assert!(is_there("match-at-1", cx), "nothing was undone");
    cx.simulate_keystrokes("z");
    wait_for(WRITE, cx);
    cx.simulate_keystrokes("enter");
    wait(cx, "taken back", move |_, cx| titles(library, cx).iter().all(|title| title.has(Gap::Match)));
}

#[gpui_kit::test]
fn matching_all_in_the_app_only_writes_nothing(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = asking_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    let films = temp.path().join("Films");
    let before = files(&films);
    go(&workspace, Route::Match(library, None), cx);
    wait_for("PushButton match-app-only", cx);
    click("PushButton match-app-only", cx);
    wait(cx, "all have a title", move |_, cx| {
        let is_idle = LibraryData::global(cx).jobs().iter().all(has_ended);
        is_idle && titles(library, cx).iter().all(|title| !title.has(Gap::Match))
    });
    assert_eq!(files(&films), before);
}

#[gpui_kit::test]
fn work_on_many_titles_asks_once(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = asking_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    let films = temp.path().join("Films");
    let items: Vec<ItemRef> = cx.update(|_, cx| titles(library, cx).iter().map(Title::item).collect());
    let watched = Command::Change(library, items.clone(), vec![BulkChange::Watched(true)]);
    asks_and_cancels("NFO", &films, command(Command::WriteNfo(library, items.clone())), cx);
    asks_and_cancels("change", &films, command(watched.clone()), cx);
    asks_and_cancels("artwork", &films, command(Command::GetArtwork(library, items.clone(), None)), cx);
    asks_and_cancels("trash", &films, command(Command::Trash(library, items.clone())), cx);
    let edit = |cx: &mut VisualTestContext| {
        go(&workspace, Route::EditMany(library, items.clone().into()), cx);
        wait_for("field-tags", cx);
        cx.simulate_input("Seaside");
        cx.simulate_keystrokes("cmd-s");
    };
    asks_and_cancels("several titles", &films, edit, cx);
    assert!(matches!(route(&workspace, cx), Route::EditMany(..)));
    assert!(cx.update(|_, cx| titles(library, cx).iter().all(|title| title.tags().is_empty() && !title.is_watched())));

    // The trash asks always, the rest does not.
    ask_before_writing(false, cx);
    asks_and_cancels("trash without questions", &films, command(Command::Trash(library, items)), cx);
    command(watched)(cx);
    wait(cx, "done without a question", move |_, cx| titles(library, cx).iter().all(Title::is_watched));
    assert!(!is_there(WRITE, cx));
}

#[gpui_kit::test]
fn sets_images_and_names_ask(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = asking_library(temp.path(), &["Salt.Road.1998", "Tin Moon (2003)"], cx);
    let films = temp.path().join("Films");
    let id = movie_named(library, "Salt Road", cx);
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let set = MovieSet {
        id: MovieSetId::NEW,
        name: "Harbour Stories".to_owned(),
        sort_name: None,
        plot: None,
        ids: Vec::new(),
        locked: LockedFields::default(),
        movies: vec![id],
        files: Vec::new(),
    };
    let set = app.save_movie_set(set.clone(), set, mm_app::Files::AppOnly);
    let set = cx.foreground_executor.block_test(set).unwrap().item.id;
    let found = cx.foreground_executor.block_test(app.suggestions(ItemRef::Movie(id))).unwrap();
    let options = mm_app::ScrapeOptions::default();
    let applied = app.apply_match(ItemRef::Movie(id), found[0].id.clone(), options, mm_app::Files::AppOnly);
    cx.foreground_executor.block_test(applied).unwrap();

    go(&workspace, Route::Set(library, set), cx);
    wait_for("PushButton take-out-0", cx);
    asks_and_cancels("movie of a set", &films, |cx| click("PushButton take-out-0", cx), cx);
    wait_for("set-movie-0", cx);
    asks_and_cancels("set", &films, |cx| click("PushButton delete", cx), cx);

    go(&workspace, Route::Artwork(ItemRef::Movie(id), ArtworkKind::Poster), cx);
    wait_for("image-1", cx);
    asks_and_cancels("image", &films, |cx| cx.simulate_keystrokes("right enter"), cx);

    go(&workspace, Route::library(library), cx);
    cx.dispatch_action(ShowRename);
    wait_for("PushButton apply-rename", cx);
    asks_and_cancels("rename", &films, |cx| cx.simulate_keystrokes("cmd-enter"), cx);
    cx.simulate_keystrokes("cmd-enter");
    wait_for(WRITE, cx);
    cx.simulate_keystrokes("enter");
    wait(cx, "renamed", |_, cx| LibraryData::global(cx).jobs().iter().all(has_ended));
    settle(cx);
    wait_for("PushButton undo-rename", cx);
    settle(cx);
    asks_and_cancels("undo of a rename", &films, |cx| click("PushButton undo-rename", cx), cx);
}

#[gpui_kit::test]
fn a_match_says_when_it_replaces_images(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (_, library, _, cx) = matching_library(temp.path(), &["Salt Road (1998)"], cx);
    let mut warns = |artwork, only_empty| {
        let options = mm_app::ScrapeOptions { artwork, only_empty, ..mm_app::ScrapeOptions::default() };
        let text = cx.update(|_, cx| match_writes(library, &options, cx)).unwrap();
        text.contains(t("confirm.images_former"))
    };
    assert!(warns(true, false));
    assert!(!warns(true, true) && !warns(false, false), "then no image goes");
}

#[gpui_kit::test]
fn whoever_allowed_to_delete_for_good_is_told_wherever_files_go(cx: &mut TestAppContext) {
    const WARNING: &str = "confirm-may-delete";
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = asking_library(temp.path(), &["Salt Road (1998)"], cx);
    let folder = temp.path().join("Films/Salt Road (1998)");
    let id = movie_named(library, "Salt Road", cx);
    let items = vec![ItemRef::Movie(id)];
    let warns = |act: &dyn Fn(&mut VisualTestContext), cx: &mut VisualTestContext| {
        act(cx);
        wait_for(WRITE, cx);
        let is_warned = is_there(WARNING, cx);
        cx.simulate_keystrokes("escape");
        settle(cx);
        is_warned
    };
    let nfo = |cx: &mut VisualTestContext| command(Command::WriteNfo(library, items.clone()))(cx);
    let trash = |cx: &mut VisualTestContext| command(Command::Trash(library, items.clone()))(cx);
    let image = |cx: &mut VisualTestContext| cx.simulate_keystrokes("right enter");
    let match_text = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| match_writes(library, &mm_app::ScrapeOptions::default(), cx)).unwrap()
    };
    assert!(!warns(&trash, cx) && !match_text(cx).contains(t("confirm.may_delete")));

    cx.update(|_, cx| cx.global_mut::<SettingsModel>().0.delete_without_trash = true);
    assert!(match_text(cx).contains(t("confirm.may_delete")));
    assert!(warns(&trash, cx));
    assert!(!warns(&nfo, cx), "a new file replaces nothing");
    fs::write(folder.join("Salt Road (1998).nfo"), "<movie><title>From elsewhere</title></movie>").unwrap();
    assert!(warns(&nfo, cx));

    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let found = cx.foreground_executor.block_test(app.suggestions(ItemRef::Movie(id))).unwrap();
    let options = mm_app::ScrapeOptions::default();
    let applied = app.apply_match(ItemRef::Movie(id), found[0].id.clone(), options, mm_app::Files::AppOnly);
    cx.foreground_executor.block_test(applied).unwrap();
    for name in ["poster.jpg", "Salt Road (1998)-poster.jpg"] {
        fs::write(folder.join(name), "old").unwrap();
    }
    go(&workspace, Route::Artwork(ItemRef::Movie(id), ArtworkKind::Poster), cx);
    wait_for("image-1", cx);
    assert!(warns(&image, cx));
}

#[gpui_kit::test]
fn a_retry_asks_before_it_matches_again(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, _, cx) = matching_library(temp.path(), &["Salt Road (1998)"], cx);
    let films = temp.path().join("Films");
    let nfo = films.join("Salt Road (1998)/Salt Road (1998).nfo");
    fs::write(&nfo, "<movie><title>Salt Road</title><plot>half a sen").unwrap();
    let items = vec![ItemRef::Movie(movie_named(library, "Salt Road", cx))];
    let options = mm_app::ScrapeOptions::default();
    let with_files = crate::app::commands::WithFiles::Yes;
    command(Command::Match(library, items, options, with_files))(cx);
    let failed = |cx: &gpui_kit::App| {
        let jobs = LibraryData::global(cx).jobs();
        let is_failed_match =
            |job: &&Job| job.progress.kind == JobKind::Scrape && has_ended(job) && job.progress.error_count > 0;
        jobs.iter().find(is_failed_match).map(|job| job.progress.id)
    };
    let poster = films.join("Salt Road (1998)/poster.jpg");
    wait(cx, "the damaged file is left alone", move |_, cx| failed(cx).is_some() && poster.exists());
    ask_before_writing(true, cx);
    let id = cx.update(|_, cx| failed(cx)).unwrap();
    go(&workspace, Route::library(library), cx);
    cx.dispatch_action(ToggleActivity);
    let button = format!("PushButton retry-{}", id.0).leak();
    wait_for(button, cx);
    asks_and_cancels("retry", &films, |cx| click(button, cx), cx);
    fs::remove_file(&nfo).unwrap();
    command(Command::Retry(id))(cx);
    wait_for("PushButton confirm-app-only", cx);
    cx.simulate_keystrokes("enter");
    wait(cx, "matched and written", |_, _| nfo.exists());
}

#[gpui_kit::test]
fn episodes_and_shows_ask(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, show, cx) = real_show(temp.path(), cx);
    ask_before_writing(true, cx);
    let shows = temp.path().join("Shows");
    let last = ItemRef::Episode(rows(show, cx).last().unwrap().id);
    for item in [last, ItemRef::Show(show)] {
        let edit = |cx: &mut VisualTestContext| {
            go(&workspace, Route::Edit(item), cx);
            wait_for("field-title", cx);
            cx.simulate_keystrokes("cmd-a");
            cx.simulate_input("Dry Dock");
            cx.simulate_keystrokes("cmd-s");
        };
        asks_and_cancels("edit", &shows, edit, cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        click("PushButton discard", cx);
        settle(cx);
    }
    let watched = Command::Change(library, vec![last], vec![BulkChange::Watched(true)]);
    asks_and_cancels("watched", &shows, command(watched), cx);
}

#[gpui_kit::test]
fn the_demo_shows_the_question_too(cx: &mut TestAppContext) {
    let (_, cx) = start("match/movies", cx);
    ask_before_writing(true, cx);
    cx.simulate_keystrokes("1");
    cx.run_until_parked();
    assert!(is_there(WRITE, cx) && is_there("match-at-0", cx));
    cx.simulate_keystrokes("tab tab");
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(!is_there(WRITE, cx));
    cx.simulate_keystrokes("1");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert!(is_there("match-at-1", cx));
}

#[gpui_kit::test]
fn the_undo_of_the_news_asks_as_well(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = asking_library(temp.path(), &["Salt Road (1998)"], cx);
    let films = temp.path().join("Films");
    wait(cx, "the video was read", |_, cx| {
        let jobs = LibraryData::global(cx).jobs();
        jobs.len() == 2 && jobs.iter().all(has_ended)
    });
    let id = movie_named(library, "Salt Road", cx);
    go(&workspace, Route::Movie(id), cx);
    go(&workspace, Route::Match(library, Some([ItemRef::Movie(id)].into())), cx);
    wait_for("candidate-1", cx);
    cx.simulate_keystrokes("2");
    wait_for("PushButton confirm-app-only", cx);
    cx.simulate_keystrokes("enter");
    wait_for("undo-toast", cx);
    // Its image comes a moment later.
    for _ in 0..500 {
        cx.run_until_parked();
        if films.join("Salt Road (1998)/poster.jpg").exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    settle(cx);
    asks_and_cancels("undo of the news", &films, |cx| click("undo-toast", cx), cx);
    assert_eq!(stored(id, cx).metadata.title, "Salt Road Again");
}

#[gpui_kit::test]
fn an_undo_while_saving_is_about_that_title_only(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let names = ["Salt Road (1998)", "Tin Moon (2003)", "Up River (2005)", "Wide Sky (2007)"];
    let (workspace, library, world, cx) = matching_library(temp.path(), &names, cx);
    ask_before_writing(true, cx);
    go(&workspace, Route::Match(library, None), cx);
    wait_for("PushButton one-by-one", cx);
    click("PushButton one-by-one", cx);
    settle(cx);
    // Takes the title on screen and presses undo while it is being saved.
    let undo_while_saving = |next: &'static str, cx: &mut VisualTestContext| {
        wait_for("candidate-1", cx);
        cx.simulate_keystrokes("1");
        wait_for(WRITE, cx);
        world.is_slow.store(true, Ordering::Relaxed);
        cx.simulate_keystrokes("enter");
        wait_for(next, cx);
        cx.executor().advance_clock(Duration::from_secs(6));
        cx.run_until_parked();
        cx.simulate_keystrokes("z");
        assert!(!is_there(WRITE, cx), "it is not saved yet");
    };
    undo_while_saving("match-at-1", cx);
    world.is_slow.store(false, Ordering::Relaxed);
    wait_for(WRITE, cx);
    cx.simulate_keystrokes("escape");
    settle(cx);

    undo_while_saving("match-at-2", cx);
    cx.simulate_keystrokes("n");
    wait_for("match-at-3", cx);
    world.is_slow.store(false, Ordering::Relaxed);
    let nfo = temp.path().join("Films/Tin Moon (2003)/Tin Moon (2003).nfo");
    wait(cx, "saved", |_, _| nfo.exists());
    wait(cx, "all is told", move |_, cx| !titles(library, cx)[1].has(Gap::Match));
    settle(cx);
    assert!(is_there("match-at-3", cx) && !is_there(WRITE, cx), "the last decision stands");
}

#[gpui_kit::test]
fn what_changed_since_the_preview_of_a_job_can_be_tried_again(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = asking_library(temp.path(), &["Salt Road (1998)"], cx);
    let films = temp.path().join("Films");
    let items = vec![ItemRef::Movie(movie_named(library, "Salt Road", cx))];
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let preview = mm_app::WritePreview::default();
    let trash = mm_app::ItemWork::Trash;
    let previewed = app.preview_work(library, items.clone(), trash, preview.clone());
    cx.foreground_executor.block_test(previewed).unwrap();
    fs::write(films.join("Salt Road (1998)/notes.txt"), "mine").unwrap();
    let job = app.start_trash(library, items, mm_app::Files::Shown(preview));
    wait(cx, "refused", move |_, cx| {
        LibraryData::global(cx).jobs().iter().any(|status| status.progress.id == job && has_ended(status))
    });
    go(&workspace, Route::library(library), cx);
    cx.dispatch_action(ToggleActivity);
    let button = format!("PushButton retry-{}", job.0).leak();
    wait_for(button, cx);
    asks_and_cancels("another try", &films, |cx| click(button, cx), cx);
}
