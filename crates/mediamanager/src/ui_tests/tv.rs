//! The page of a show with its seasons and episodes, and their forms.

use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;

use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext};
use mm_app::{Files, ScrapeOptions};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{EpisodeId, ItemRef, LibraryId, RootId, ShowId};
use mm_domain::library::{Library, LibraryKind, LibraryRoot};
use mm_domain::locks::LockableField;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::rows::EpisodeRow;
use mm_domain::tv::{Episode, EpisodeNumber};

use super::harness::{start, start_real, wait};
use super::movie::{click, go, route, titles, wait_for};
use super::providers::start_with_source;
use super::sets::wait_for_answer;
use crate::app::backend::Backend;
use crate::app::demo::link::Link;
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::ui::shell::Workspace;
use crate::ui::tv::{open_numbers, open_order};

/// The first show of the series: a double episode, a hole in season 2, specials, and a file without a number.
fn open_show(cx: &mut TestAppContext) -> (Entity<Workspace>, Route, &mut VisualTestContext) {
    let (workspace, cx) = start("lib/series", cx);
    let show = Link::parse("show/series-0").route;
    go(&workspace, show.clone(), cx);
    (workspace, show, cx)
}

fn is_there(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    cx.debug_bounds(selector).is_some()
}

#[gpui_kit::test]
fn arrows_change_the_show_until_an_episode_is_chosen(cx: &mut TestAppContext) {
    let (workspace, show, cx) = open_show(cx);
    cx.simulate_keystrokes("right");
    let next = route(&workspace, cx);
    assert!(matches!(next, Route::Show(_)) && next != show);
    cx.simulate_keystrokes("left");
    assert_eq!(route(&workspace, cx), show);

    cx.simulate_keystrokes("down");
    assert!(is_there("parts", cx), "the first file holds two episodes");
    cx.simulate_keystrokes("right");
    assert_eq!(route(&workspace, cx), show, "now the arrows go through the episodes");
    assert!(!is_there("parts", cx) && is_there("still", cx));
    assert!(is_there("episode-card", cx), "the keyboard shows what the mouse shows");

    cx.simulate_keystrokes("a");
    assert!(matches!(route(&workspace, cx), Route::Artwork(ItemRef::Episode(_), ArtworkKind::Thumb)));
    cx.simulate_keystrokes("escape");
    assert_eq!(route(&workspace, cx), show);
}

#[gpui_kit::test]
fn escape_goes_back_step_by_step(cx: &mut TestAppContext) {
    let (workspace, show, cx) = open_show(cx);
    cx.simulate_keystrokes("down right x");
    assert!(is_there("PushButton clear", cx), "an episode is selected");
    cx.simulate_keystrokes("escape");
    assert!(!is_there("PushButton clear", cx));
    assert!(is_there("side-title", cx), "the episode is still told about");
    cx.simulate_keystrokes("escape");
    assert!(!is_there("side-title", cx), "the panel is back at the show");
    assert_eq!(route(&workspace, cx), show);
    cx.simulate_keystrokes("escape");
    assert!(matches!(route(&workspace, cx), Route::Library { .. }));
}

#[gpui_kit::test]
fn the_name_of_what_is_shown_can_be_copied(cx: &mut TestAppContext) {
    let copy = |button: &'static str, cx: &mut VisualTestContext| {
        click(button, cx);
        cx.read_from_clipboard().and_then(|item| item.text()).unwrap()
    };
    let (workspace, show, cx) = open_show(cx);
    let Route::Show(id) = show else { panic!("{show:?}") };
    let name = |item: ItemRef, cx: &mut VisualTestContext| {
        cx.update(|_, cx| LibraryData::global(cx).find(item).unwrap().1.name().to_owned())
    };
    let expected = name(ItemRef::Show(id), cx);
    assert_eq!(copy("PushButton copy-title", cx), expected);
    click("season-0", cx);
    let season = copy("PushButton copy-side-title", cx);
    click("block-0", cx);
    let episode = copy("PushButton copy-side-title", cx);
    assert!(season != expected && episode != season, "{season}, {episode}");
    assert_eq!(route(&workspace, cx), show, "copying leaves the page as it is");

    // The case of a movie opens with an animation, which moves the button.
    cx.update(|_, cx| gpui_kit::base::set_reduce_motion_preference(gpui_kit::base::ReduceMotionPreference::Reduce, cx));
    let movie = Link::parse("movie/movies-9").route;
    go(&workspace, movie.clone(), cx);
    let Route::Movie(id) = movie else { panic!("{movie:?}") };
    let expected = name(ItemRef::Movie(id), cx);
    assert_eq!(copy("PushButton copy-title", cx), expected);

    go(&workspace, Link::parse("set/movies-2").route, cx);
    assert_ne!(copy("PushButton copy-title", cx), expected);
}

#[gpui_kit::test]
fn a_season_and_an_episode_open_beside_the_shelf(cx: &mut TestAppContext) {
    let (workspace, show, cx) = open_show(cx);
    click("season-0", cx);
    assert!(is_there("side-title", cx));
    cx.simulate_keystrokes("e");
    assert!(matches!(route(&workspace, cx), Route::Edit(ItemRef::Season(_))));
    assert!(is_there("field-title", cx), "the season is found again");
    cx.simulate_keystrokes("escape");
    assert_eq!(route(&workspace, cx), show);

    click("block-0", cx);
    cx.simulate_keystrokes("e");
    assert!(matches!(route(&workspace, cx), Route::Edit(ItemRef::Episode(_))));
}

#[gpui_kit::test]
fn a_range_leaves_out_holes_and_takes_both_episodes_of_a_double_file(cx: &mut TestAppContext) {
    let (workspace, _, cx) = open_show(cx);
    click("block-0", cx);
    let shift = Modifiers { shift: true, ..Default::default() };
    // Season 1 has 9 files with 10 episodes, season 2 lacks its episode 5.
    let last = cx.debug_bounds("block-15").unwrap();
    cx.simulate_click(last.center(), shift);
    cx.run_until_parked();
    click("PushButton text-cursor-input", cx);
    let route = route(&workspace, cx);
    let Route::Rename(_, Some(items)) = route else { panic!("{route:?}") };
    assert_eq!(items.len(), 16, "16 blocks, one of them a hole, one of them double");
}

#[gpui_kit::test]
fn a_show_with_1200_episodes_goes_to_its_end(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/kids", cx);
    go(&workspace, Link::parse("show/kids-9").route, cx);
    let (first, last) = ("season-0", "season-1");
    assert!(is_there(first, cx) && !is_there(last, cx), "only what is in sight is drawn");
    cx.simulate_keystrokes("down");
    for _ in 0..100 {
        cx.simulate_keystrokes("down");
    }
    assert!(!is_there(first, cx));
    assert!(is_there("side-title", cx));
}

#[gpui_kit::test]
fn a_hole_offers_the_files_that_could_fill_it(cx: &mut TestAppContext) {
    let (_, _, cx) = open_show(cx);
    // Season 2 lacks its episode 5; there are other files in the season, and one without a number.
    click("block-13", cx);
    assert!(is_there("assign", cx) && is_there("PushButton collect", cx));
    click("block-0", cx);
    assert!(!is_there("assign", cx) && !is_there("PushButton collect", cx));
}

/// A library with one show, in `folder`: a double file, a second episode, and one in season 2.
pub fn real_show<'a>(
    folder: &Path,
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, LibraryId, ShowId, &'a mut VisualTestContext) {
    let (workspace, cx) = start_real(&folder.join("data"), cx);
    let (library, show) = add_show(folder, &workspace, cx);
    (workspace, library, show, cx)
}

/// The library of [`real_show`], with the page of the show.
fn add_show(folder: &Path, workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (LibraryId, ShowId) {
    let shows = folder.join("Shows");
    for name in
        ["Season 01/Tidewater S01E01-E02.mkv", "Season 01/Tidewater S01E03.mkv", "Season 02/Tidewater S02E01.mkv"]
    {
        let file = shows.join("Tidewater (2016)").join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, b"not a video").unwrap();
    }
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let library = Library {
        id: LibraryId::NEW,
        name: "Shows".to_owned(),
        kind: LibraryKind::Tv,
        color: "blue".to_owned(),
        icon: "tv".to_owned(),
        roots: vec![LibraryRoot { id: RootId::NEW, path: shows }],
        metadata_language: "en".to_owned(),
        set_info_folder: None,
        profile: None,
        rename_profile: None,
    };
    let library = cx.foreground_executor.block_test(app.save_library(library)).unwrap();
    app.start_scan(library);
    wait(cx, "the show is there", move |_, cx| titles(library, cx).len() == 1);
    let ItemRef::Show(show) = cx.update(|_, cx| titles(library, cx)[0].item()) else { panic!("no show") };
    go(workspace, Route::Show(show), cx);
    wait_for("block-0", cx);
    (library, show)
}

pub fn rows(show: ShowId, cx: &mut VisualTestContext) -> Vec<EpisodeRow> {
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    cx.foreground_executor.block_test(app.episodes(show)).unwrap()
}

fn stored(id: EpisodeId, cx: &mut VisualTestContext) -> Episode {
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    cx.foreground_executor.block_test(app.episode(id)).unwrap().unwrap()
}

#[gpui_kit::test]
fn a_double_file_is_one_block_and_watched_as_a_whole(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (_, library, show, cx) = real_show(temp.path(), cx);
    assert!(!is_there("block-3", cx) && is_there("block-2", cx), "three files");

    click("block-0", cx);
    assert!(is_there("parts", cx));
    cx.simulate_keystrokes("x enter");
    wait(cx, "both are watched", move |_, cx| match &titles(library, cx)[0].row {
        crate::app::title::TitleRow::Show(row) => row.watched_count == 2,
        _ => false,
    });
    let watched: Vec<bool> = rows(show, cx).iter().map(|row| row.watched).collect();
    assert_eq!(watched, [true, true, false, false]);
}

#[gpui_kit::test]
fn an_edited_episode_moves_to_its_new_number_and_is_locked(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, _, show, cx) = real_show(temp.path(), cx);
    let last = rows(show, cx).last().unwrap().id;
    go(&workspace, Route::Edit(ItemRef::Episode(last)), cx);
    wait_for("field-title", cx);
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("Dry Dock");
    // The center of the line is beside its short field.
    let line = cx.debug_bounds("field-aired").unwrap();
    let field = line.origin + gpui_kit::point(gpui_kit::px(200.), gpui_kit::px(15.));
    cx.simulate_click(field, Modifiers::default());
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("seven");
    cx.simulate_keystrokes("cmd-s");
    assert!(is_there("problem-aired", cx));

    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("3x07");
    cx.simulate_keystrokes("cmd-s");
    let shown = workspace.clone();
    wait(cx, "back on the show", move |_, cx| *shown.read(cx).route() == Route::Show(show));
    let episode = stored(last, cx);
    assert_eq!(episode.metadata.title, "Dry Dock");
    assert_eq!(episode.numbers.aired, Some(EpisodeNumber { season: 3, episode: 7 }));
    assert_eq!(episode.locked.fields, [LockableField::Title].into());
}

#[gpui_kit::test]
fn a_season_gets_a_name(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, _, show, cx) = real_show(temp.path(), cx);
    click("season-0", cx);
    cx.simulate_keystrokes("e");
    wait_for("field-title", cx);
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("The Silt");
    cx.simulate_keystrokes("cmd-s");
    let shown = workspace.clone();
    wait(cx, "back on the show", move |_, cx| *shown.read(cx).route() == Route::Show(show));
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let detail = cx.foreground_executor.block_test(app.show(show)).unwrap().unwrap();
    assert!(detail.seasons.iter().any(|season| season.metadata.title == "The Silt"));
}

/// Number and title of the episodes with a file.
fn present(show: ShowId, cx: &mut VisualTestContext) -> Vec<(u32, u32, String)> {
    let rows = rows(show, cx).into_iter().filter(EpisodeRow::has_video);
    rows.map(|row| (row.number.unwrap().season, row.number.unwrap().episode, row.title)).collect()
}

#[gpui_kit::test]
fn files_get_other_numbers(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (_, _, show, cx) = real_show(temp.path(), cx);
    // The double file and the one after it.
    click("block-0", cx);
    cx.simulate_keystrokes("x right x");
    click("PushButton hash", cx);
    wait_for("numbers", cx);
    assert!(is_there("numbers-1", cx) && !is_there("numbers-2", cx));
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("S01E04-");
    cx.simulate_keystrokes("enter");
    assert!(is_there("numbers", cx), "not a number yet");
    cx.simulate_input("E05");
    click("PushButton count-on", cx);
    click("PushButton save-numbers", cx);
    let expected = [(1, 4), (1, 5), (1, 6), (2, 1)];
    wait_for_answer(
        cx,
        |app| app.episodes(show),
        |rows| rows.iter().filter_map(|row| row.number).map(|number| (number.season, number.episode)).eq(expected),
    );
}

#[gpui_kit::test]
fn the_dialog_says_which_episode_is_locked(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (_, _, show, cx) = real_show(temp.path(), cx);
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let id = rows(show, cx).iter().find(|row| row.number.is_some_and(|number| number.season == 2)).unwrap().id;
    let before = cx.foreground_executor.block_test(app.episode(id)).unwrap().unwrap();
    let mut locked = before.clone();
    locked.locked.all = true;
    cx.foreground_executor.block_test(app.save_episode(before, locked, Files::AppOnly)).unwrap();
    let library = cx.foreground_executor.block_test(app.show(show)).unwrap().unwrap().show.library_id;
    cx.update(|window, cx| open_numbers(library, &[ItemRef::Episode(id)], window, cx));
    wait_for("numbers", cx);
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("S02E09");
    cx.simulate_keystrokes("enter");
    wait_for("numbers-trouble", cx);
    // What was typed is still there.
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("S02E01");
    cx.simulate_keystrokes("enter");
    assert!(is_there("numbers-trouble", cx), "nothing is different");
    assert_eq!(present(show, cx).last().map(|(season, episode, _)| (*season, *episode)), Some((2, 1)));
}

#[gpui_kit::test]
fn another_order_shows_what_changes_first(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, world, cx) = start_with_source(temp.path(), cx);
    let (library, show) = add_show(temp.path(), &workspace, cx);
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let id = ExternalId { provider: Provider::Tmdb, value: "Tidewater".to_owned() };
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    cx.foreground_executor.block_test(app.apply_match(ItemRef::Show(show), id, options, Files::Write)).unwrap();
    let line = |episode, title: &str| (1, episode, title.to_owned());
    let other = (2, 1, String::new());
    let before = [line(1, "One"), line(2, "Two"), line(3, "Three"), other.clone()];
    assert_eq!(present(show, cx), before);

    cx.update(|window, cx| open_order(library, show, window, cx));
    wait_for("order-choice", cx);
    world.is_broken.store(true, Ordering::Relaxed);
    click("order-choice", cx);
    cx.simulate_keystrokes("up enter");
    wait_for("order-trouble", cx);
    world.is_broken.store(false, Ordering::Relaxed);
    click("PushButton try-again", cx);
    wait_for("order-files", cx);
    assert_eq!(present(show, cx), before, "nothing changes yet");
    world.is_reordered.store(true, Ordering::Relaxed);
    cx.simulate_keystrokes("enter");
    wait_for("order-has-changed", cx);
    assert_eq!(present(show, cx), before, "it is not what was shown");
    cx.simulate_keystrokes("enter");
    wait_for_answer(cx, |app| app.show(show), |detail| detail.unwrap().show.alternative.is_some());
    assert_eq!(present(show, cx)[..3], [line(1, "Two"), line(2, "One"), line(3, "Three")]);
}

#[gpui_kit::test]
fn a_version_of_an_episode_goes_from_its_list_of_files(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let season = temp.path().join("Shows/Tidewater (2016)/Season 01");
    fs::create_dir_all(&season).unwrap();
    let small = season.join("Tidewater S01E03.720p.mkv");
    fs::write(&small, "small").unwrap();
    let (workspace, _, cx) = start_with_source(temp.path(), cx);
    let (_, show) = add_show(temp.path(), &workspace, cx);
    let trash = "PushButton trash-version-0";
    click("block-0", cx);
    wait_for("side-title", cx);
    assert!(!is_there(trash, cx), "it has one video");
    click("block-1", cx);
    wait_for(trash, cx);
    let episode = rows(show, cx)[2].id;
    let names = |cx: &mut VisualTestContext| -> Vec<String> {
        let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
        let episode = cx.foreground_executor.block_test(app.episode(episode)).unwrap().unwrap();
        let mut files = episode.files;
        files.sort_by(|a, b| a.path.cmp(&b.path));
        files.iter().map(|file| file.path.file_name().unwrap().to_string_lossy().into_owned()).collect()
    };
    let before = names(cx);
    assert_eq!(before, ["Tidewater S01E03.720p.mkv", "Tidewater S01E03.mkv"]);
    click(trash, cx);
    wait_for("PushButton confirm-write", cx);
    cx.simulate_keystrokes("enter");
    let gone = small.clone();
    wait(cx, "one is gone", move |_, _| !gone.exists());
    assert!(season.join("Tidewater S01E03.mkv").exists());
    for _ in 0..500 {
        if !is_there(trash, cx) {
            break;
        }
        // The library is read again after a moment.
        cx.executor().advance_clock(std::time::Duration::from_millis(500));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!is_there(trash, cx), "the list is loaded again");
    assert_eq!(names(cx), ["Tidewater S01E03.mkv"]);
}
