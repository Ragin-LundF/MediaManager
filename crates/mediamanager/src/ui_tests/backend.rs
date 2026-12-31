//! The window on a real library: `mm-app` works on empty files in temporary folders.

use std::fs;
use std::path::Path;

use gpui_kit::{App, TestAppContext, VisualTestContext};
use mm_domain::library::LibraryKind;
use mm_domain::settings::ColorMode;

use super::harness::{start_real, wait};
use super::movie::wait_for;
use crate::app::actions::{AddLibrary, Quit};
use crate::app::backend::{self, Backend, Opened};
use crate::app::commands::{Command, obstacle};
use crate::app::library_data::{LibraryData, Trouble};
use crate::app::library_look::{Layout, Looks};
use crate::app::route::Route;
use crate::app::settings_model::SettingsModel;
use crate::app::title::Title;
use crate::ui::images;

fn movie(folder: &Path, name: &str) {
    let folder = folder.join(name);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(format!("{name}.mkv")), b"not a video").unwrap();
}

fn titles(cx: &App) -> usize {
    let data = LibraryData::global(cx);
    data.libraries().first().and_then(|library| data.shelf(library.id)).map_or(0, |shelf| shelf.titles.len())
}

/// Adds `folder` as the user does.
fn add(folder: &Path, kind: &str, cx: &mut VisualTestContext) {
    cx.dispatch_action(AddLibrary);
    cx.run_until_parked();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files);
        Some(vec![folder.to_owned()])
    });
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "asks for the kind");
    cx.simulate_prompt_answer(kind);
}

#[gpui_kit::test]
fn a_folder_becomes_a_library_that_follows_the_files(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let films = temp.path().join("Films");
    movie(&films, "Paper Lanterns (2011)");
    movie(&films, "Salt Road (1998)");
    let (workspace, cx) = start_real(&temp.path().join("data"), cx);
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.route().clone()), Route::FirstRun);

    add(&films, "Movies", cx);
    wait(cx, "both movies are on the shelf", |_, cx| titles(cx) == 2);
    let id = cx.update(|_, cx| {
        let library = &LibraryData::global(cx).libraries()[0];
        assert_eq!((library.name.as_str(), library.kind), ("Films", LibraryKind::Movies));
        library.id
    });
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.route().clone()), Route::library(id));
    cx.update(|_, cx| {
        assert_eq!(obstacle(&Command::Scan(id), id, cx), None);
        assert!(LibraryData::global(cx).jobs().iter().any(|job| job.library == Some(id)));
    });

    movie(&films, "The Quiet Harbour (2020)");
    cx.simulate_keystrokes("cmd-r");
    wait(cx, "the new movie arrives", |_, cx| titles(cx) == 3);

    // The drive goes away and comes back; the titles stay.
    fs::rename(&films, temp.path().join("away")).unwrap();
    cx.simulate_keystrokes("cmd-r");
    let is_offline = move |cx: &App| {
        matches!(LibraryData::global(cx).trouble(id), Some(Trouble::DriveMissing { is_whole_library: true, .. }))
    };
    wait(cx, "the drive is missing", move |_, cx| is_offline(cx));
    assert_eq!(cx.update(|_, cx| titles(cx)), 3);
    fs::rename(temp.path().join("away"), &films).unwrap();
    cx.simulate_keystrokes("cmd-r");
    wait(cx, "the drive is back", move |_, cx| !is_offline(cx));

    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    drop(app.remove_library(id));
    wait(cx, "the library is gone", |_, cx| LibraryData::global(cx).libraries().is_empty());
    assert_eq!(workspace.read_with(cx, |workspace, _| workspace.route().clone()), Route::FirstRun);
}

#[gpui_kit::test]
fn episodes_without_a_folder_are_listed_instead_of_an_empty_shelf(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let series = temp.path().join("Series");
    fs::create_dir(&series).unwrap();
    fs::write(series.join("Dark.S01E01.mkv"), b"not a video").unwrap();
    let (_, cx) = start_real(&temp.path().join("data"), cx);
    add(&series, "Series", cx);
    wait_for("unassigned", cx);

    movie(&series, "Dark");
    fs::remove_file(series.join("Dark.S01E01.mkv")).unwrap();
    fs::rename(series.join("Dark/Dark.mkv"), series.join("Dark/Dark.S01E01.mkv")).unwrap();
    cx.simulate_keystrokes("cmd-r");
    wait(cx, "the show arrives", |_, cx| titles(cx) == 1);
    assert!(cx.debug_bounds("unassigned").is_none());
}

#[gpui_kit::test]
fn a_poster_file_colors_the_spine(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let films = temp.path().join("Films");
    movie(&films, "Salt Road (1998)");
    let poster = image::RgbImage::from_pixel(200, 300, image::Rgb([20, 40, 120]));
    poster.save(films.join("Salt Road (1998)/poster.png")).unwrap();
    let (_, cx) = start_real(&temp.path().join("data"), cx);
    add(&films, "Movies", cx);
    wait(cx, "the movie is on the shelf", |_, cx| titles(cx) == 1);
    cx.simulate_keystrokes("v");
    assert_eq!(cx.update(|_, cx| Looks::of(LibraryData::global(cx).libraries()[0].id, cx).layout), Layout::Shelf);
    wait(cx, "the colours of the poster", |_, cx| {
        let data = LibraryData::global(cx);
        let shelf = data.libraries().first().and_then(|library| data.shelf(library.id));
        let poster = shelf.and_then(|shelf| shelf.titles.first()).and_then(Title::poster);
        let colors = poster.and_then(|poster| images::known_spine(poster, cx));
        colors.is_some_and(|colors| colors.background.b > 0.4 && colors.background.r < 0.1)
    });
}

#[gpui_kit::test]
fn cancelling_adds_nothing(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (_, cx) = start_real(&temp.path().join("data"), cx);
    add(temp.path(), "Cancel", cx);
    cx.run_until_parked();
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    assert_eq!(cx.foreground_executor.block_test(app.libraries()).unwrap(), []);
}

/// Another start on what is saved. On a copy, because the first app still has the data.
fn open_again(data: &Path, cx: &VisualTestContext) -> Opened {
    let copy = data.with_extension("copy");
    fs::create_dir_all(&copy).unwrap();
    for file in fs::read_dir(data).unwrap().map(Result::unwrap).filter(|file| file.path().is_file()) {
        fs::copy(file.path(), copy.join(file.file_name())).unwrap();
    }
    cx.foreground_executor.block_test(backend::open(copy)).unwrap()
}

#[gpui_kit::test]
fn settings_and_looks_survive_a_restart(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    movie(&temp.path().join("Films"), "Salt Road (1998)");
    let (_, cx) = start_real(&data, cx);
    add(&temp.path().join("Films"), "Movies", cx);
    wait(cx, "the movie is on the shelf", |_, cx| titles(cx) == 1);
    let id = cx.update(|_, cx| LibraryData::global(cx).libraries()[0].id);
    cx.simulate_keystrokes("v");
    cx.update(|_, cx| cx.global_mut::<SettingsModel>().0.appearance.color_mode = ColorMode::Dark);

    // After a pause, both are written on other threads.
    let looks = data.join("looks.json");
    wait(cx, "both are saved", move |_, cx| {
        let settings = gpui_kit::block_on(Backend::app(cx).unwrap().settings()).unwrap();
        settings.appearance.color_mode == ColorMode::Dark && looks.exists()
    });
    let opened = open_again(&data, cx);
    assert_eq!(opened.settings.appearance.color_mode, ColorMode::Dark);
    cx.update(|_, cx| {
        cx.set_global(opened.looks);
        assert_eq!(Looks::of(id, cx).layout, Layout::Shelf);
    });
}

#[gpui_kit::test]
fn quitting_saves_what_was_just_changed(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let (_, cx) = start_real(&data, cx);
    cx.update(|_, cx| {
        cx.global_mut::<SettingsModel>().0.appearance.color_mode = ColorMode::Dark;
        cx.global_mut::<Looks>().cover_width = 211.;
    });
    cx.run_until_parked();
    // No time passes, so nothing is saved yet.
    cx.dispatch_action(Quit);
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
    let opened = open_again(&data, cx);
    assert_eq!(opened.settings.appearance.color_mode, ColorMode::Dark);
    assert!((opened.looks.cover_width - 211.).abs() < 0.1);
}
