use std::fs;
use std::path::Path;

use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::LibraryId;
use mm_domain::library::{Library, LibraryKind};
use mm_domain::metadata::Provider;
use mm_domain::profile::MediaServer;
use mm_domain::settings::{ScanInterval, Settings};

use super::harness::{start, start_real, wait};
use crate::app::actions::OpenSettings;
use crate::app::backend::Backend;
use crate::app::demo::{MOVIES, SERIES};
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;
use crate::ui::settings::{Goal, Group, Hit, SettingsView};
use crate::ui::theme::theme;

/// Opens the settings in a window of the test.
pub fn open<'a>(cx: &mut VisualTestContext) -> (Entity<SettingsView>, &'a mut VisualTestContext) {
    let opened = cx.update(|_, cx| crate::ui::settings::open_window(cx));
    cx.run_until_parked();
    let (handle, view) = cx.foreground_executor.block_test(opened).expect("open the settings");
    let cx = VisualTestContext::from_window(handle, cx).into_mut();
    // So tall that every control can be clicked without scrolling.
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1080.), gpui_kit::px(2400.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (view, cx)
}

#[track_caller]
pub fn click(selector: &'static str, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    let bounds = cx.debug_bounds(selector).unwrap_or_else(|| panic!("no {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

/// Clicks the control at the right end of a row.
#[track_caller]
pub fn click_end(row: &'static str, from_right: f32, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    let bounds = cx.debug_bounds(row).unwrap_or_else(|| panic!("no {row}"));
    let end = gpui_kit::point(bounds.right() - gpui_kit::px(from_right), bounds.top() + gpui_kit::px(27.));
    cx.simulate_click(end, Modifiers::none());
    cx.run_until_parked();
}

pub fn show(view: &Entity<SettingsView>, group: Group, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| view.open_group(group, window, cx));
    cx.run_until_parked();
}

fn settings(cx: &mut VisualTestContext) -> Settings {
    cx.update(|_, cx| cx.global::<SettingsModel>().0.clone())
}

fn library(id: LibraryId, cx: &mut VisualTestContext) -> Library {
    cx.update(|_, cx| LibraryData::global(cx).library(id).cloned()).expect("the library exists")
}

#[gpui_kit::test]
fn every_setting_the_search_knows_is_on_its_page(cx: &mut TestAppContext) {
    let (_, main) = start("lib/movies", cx);
    let (view, cx) = open(main);
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1080.), gpui_kit::px(600.)));
    for group in Group::ALL {
        for (row, _) in group.rows() {
            show(&view, group, cx);
            view.update_in(cx, |view, window, cx| view.go_to(Hit { group, row: Some(row) }, window, cx));
            cx.run_until_parked();
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            let selector: &'static str = format!("row {row}").leak();
            let bounds = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{row} is not in {group:?}"));
            let height = cx.update(|window, _| window.viewport_size().height);
            assert!(bounds.top() >= gpui_kit::px(0.) && bounds.top() < height, "{row} is out of sight");
        }
    }
}

#[gpui_kit::test]
fn the_search_leads_to_a_setting_by_its_other_names(cx: &mut TestAppContext) {
    let (_, main) = start("lib/movies", cx);
    let (_, cx) = open(main);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("dark mode");
    cx.run_until_parked();
    assert!(cx.debug_bounds("hit 0").is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("row settings.mode").is_some());

    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("qqq");
    cx.run_until_parked();
    assert!(cx.debug_bounds("no hits").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("row settings.mode").is_some(), "back on the page before");
}

#[gpui_kit::test]
fn a_theme_changes_all_windows_at_once_and_says_so(cx: &mut TestAppContext) {
    let (_, main) = start("lib/movies", cx);
    let (view, cx) = open(main);
    show(&view, Group::Appearance, cx);
    assert!(cx.debug_bounds("saved").is_none());
    click("theme lichtspiel", cx);
    assert_eq!(cx.update(|_, cx| theme(cx).name), "lichtspiel");
    assert_eq!(settings(cx).appearance.theme, "lichtspiel");
    cx.executor().advance_clock(std::time::Duration::from_millis(600));
    cx.run_until_parked();
    assert!(cx.debug_bounds("saved").is_some());
    cx.executor().advance_clock(std::time::Duration::from_secs(3));
    cx.run_until_parked();
    assert!(cx.debug_bounds("saved").is_none());
}

#[gpui_kit::test]
fn the_file_tree_follows_the_servers(cx: &mut TestAppContext) {
    let (_, main) = start("lib/movies", cx);
    let (view, cx) = open(main);
    show(&view, Group::Servers, cx);
    assert!(cx.debug_bounds("file poster.jpg").is_some(), "Plex is on");
    click_end("row settings.plex", 18., cx);
    assert!(!settings(cx).default_profile.servers.contains(&MediaServer::Plex));
    assert!(cx.debug_bounds("file poster.jpg").is_none());
    assert!(cx.debug_bounds("file Halogen (2016)-poster.jpg").is_some(), "Emby and Jellyfin are on");
}

#[gpui_kit::test]
fn a_library_gets_its_own_rules_and_gives_them_back(cx: &mut TestAppContext) {
    let (_, main) = start("lib/movies", cx);
    let (view, cx) = open(main);
    view.update_in(cx, |view, window, cx| view.show(Goal::RulesOf(SERIES), window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("shared rules").is_some());

    click_end("row settings.poster", 18., cx);
    let own = library(SERIES, cx).profile.expect("own rules");
    assert!(!own.artwork.contains(&ArtworkKind::Poster));
    assert!(settings(cx).default_profile.artwork.contains(&ArtworkKind::Poster), "the shared rules stay");
    assert_eq!(library(MOVIES, cx).profile, None);

    // The mark with the way back stands left of the switch.
    click_end("row settings.poster", 68., cx);
    assert!(library(SERIES, cx).profile.expect("still its own").artwork.contains(&ArtworkKind::Poster));
}

#[gpui_kit::test]
fn sizes_and_actors_are_chosen_for_one_library(cx: &mut TestAppContext) {
    let (_, main) = start("lib/movies", cx);
    let (view, cx) = open(main);
    view.update_in(cx, |view, window, cx| view.show(Goal::RulesOf(SERIES), window, cx));
    cx.run_until_parked();
    // Some explanations have two lines, and the control stands in the middle.
    let click_control = |row: &'static str, from_right: f32, cx: &mut VisualTestContext| {
        let bounds = cx.debug_bounds(row).unwrap_or_else(|| panic!("no {row}"));
        let control = gpui_kit::point(bounds.right() - gpui_kit::px(from_right), bounds.center().y);
        cx.simulate_click(control, Modifiers::none());
        cx.run_until_parked();
    };
    click_control("row settings.actor_images", 18., cx);
    click_control("row settings.extrafanart", 18., cx);
    show(&view, Group::Artwork, cx);
    click_control("row settings.to_jpeg", 18., cx);
    // The menu starts with "Keep the size", then comes the largest one.
    click_control("row settings.max_side", 30., cx);
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();

    let own = library(SERIES, cx).profile.expect("own rules");
    assert!(own.actor_images && own.converts_to_jpeg && own.artwork.contains(&ArtworkKind::Extrafanart));
    assert_eq!(own.max_image_side, Some(3840));
    assert!(cx.debug_bounds("row settings.extra_count").is_some());
    let shared = settings(cx).default_profile;
    assert!(!shared.actor_images && !shared.converts_to_jpeg && shared.max_image_side.is_none());
}

#[gpui_kit::test]
fn a_template_with_a_mistake_is_explained_and_not_saved(cx: &mut TestAppContext) {
    let (_, main) = start("lib/movies", cx);
    let (view, cx) = open(main);
    show(&view, Group::Renaming, cx);
    let before = settings(cx).default_profile.templates.movie_folder;
    let row = cx.debug_bounds("row settings.movie_folder").unwrap();
    let input = gpui_kit::point(row.center().x, row.bottom() - gpui_kit::px(24.));
    cx.simulate_click(input, Modifiers::none());
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("${titel}");
    cx.run_until_parked();
    assert!(cx.debug_bounds("problem").is_some());
    assert_eq!(settings(cx).default_profile.templates.movie_folder, before);

    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("${title}");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("problem").is_none());
    assert_eq!(settings(cx).default_profile.templates.movie_folder, "${title}");
}

fn movie(folder: &Path, name: &str) {
    fs::create_dir_all(folder.join(name)).unwrap();
    fs::write(folder.join(name).join(format!("{name}.mkv")), b"not a video").unwrap();
}

/// Answers the folder dialog.
pub fn choose(folder: &Path, cx: &mut VisualTestContext) {
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files);
        Some(vec![folder.to_owned()])
    });
}

#[gpui_kit::test]
fn a_real_library_is_added_changed_and_removed(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let temp = temp.path().canonicalize().unwrap();
    let (films, more) = (temp.join("Films"), temp.join("More"));
    movie(&films, "Salt Road (1998)");
    movie(&more, "Paper Lanterns (2011)");
    fs::create_dir_all(films.join("Sets")).unwrap();
    let (_, main) = start_real(&temp.join("data"), cx);
    let (view, cx) = open(main);

    click("PushButton add-library", cx);
    choose(&films, cx);
    wait_for("new library", cx);
    cx.simulate_keystrokes("enter");
    wait(cx, "the library is there", |_, cx| LibraryData::global(cx).libraries().len() == 1);
    let id = cx.update(|_, cx| LibraryData::global(cx).libraries()[0].id);
    assert_eq!((library(id, cx).name.as_str(), library(id, cx).kind), ("Films", LibraryKind::Movies));
    let titles = |cx: &gpui_kit::App, id| LibraryData::global(cx).shelf(id).map_or(0, |shelf| shelf.titles.len());
    wait(cx, "it was scanned", move |_, cx| titles(cx, id) == 1);

    // Two quick changes and a folder: none overwrites another.
    view.update_in(cx, |view, window, cx| view.open_library(id, window, cx));
    click("color violet", cx);
    click("color green", cx);
    click("PushButton add-folder", cx);
    choose(&more, cx);
    wait(cx, "all changes are stored", move |_, cx| {
        let library = LibraryData::global(cx).library(id).unwrap();
        library.color == "green" && library.roots.len() == 2 && titles(cx, id) == 2
    });

    // A folder inside another one.
    click("PushButton add-folder", cx);
    choose(&films.join("Sets"), cx);
    wait_for("problem", cx);
    assert_eq!(library(id, cx).roots.len(), 2);

    // The folder for sets has to lie in the library.
    click("PushButton set-folder", cx);
    choose(&temp.join("data"), cx);
    wait_for("problem", cx);
    assert_eq!(library(id, cx).set_info_folder, None);
    click("PushButton set-folder", cx);
    choose(&films.join("Sets"), cx);
    let sets = films.join("Sets");
    wait(cx, "the folder for sets is stored", move |_, cx| {
        LibraryData::global(cx).library(id).unwrap().set_info_folder.as_ref() == Some(&sets)
    });

    click("PushButton remove-library", cx);
    assert_eq!(cx.update(|_, cx| LibraryData::global(cx).libraries().len()), 1, "asks first");
    let question = cx.debug_bounds("dialog-0").expect("the question");
    let confirm = question.bottom_right() - gpui_kit::point(gpui_kit::px(50.), gpui_kit::px(32.));
    cx.simulate_click(confirm, Modifiers::none());
    wait(cx, "the library is gone", |_, cx| LibraryData::global(cx).libraries().is_empty());
    assert!(films.join("Salt Road (1998)/Salt Road (1998).mkv").exists());
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    assert_eq!(cx.foreground_executor.block_test(app.libraries()).unwrap(), []);
}

#[gpui_kit::test]
fn a_movie_library_takes_series_too(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let temp = temp.path().canonicalize().unwrap();
    let films = temp.join("Films");
    movie(&films, "Salt Road (1998)");
    fs::create_dir_all(films.join("Tidewater")).unwrap();
    fs::write(films.join("Tidewater/Tidewater S01E01.mkv"), b"not a video").unwrap();
    let (_, main) = start_real(&temp.join("data"), cx);
    let (view, cx) = open(main);
    click("PushButton add-library", cx);
    choose(&films, cx);
    wait_for("new library", cx);
    cx.simulate_keystrokes("enter");
    let shows = |cx: &gpui_kit::App| {
        let library = LibraryData::global(cx).libraries().first()?;
        let titles = &LibraryData::global(cx).shelf(library.id)?.titles;
        Some((titles.len(), titles.iter().filter(|title| title.item().is_of_show()).count()))
    };
    wait(cx, "it was scanned", move |_, cx| shows(cx) == Some((2, 0)));
    let id = cx.update(|_, cx| LibraryData::global(cx).libraries()[0].id);

    view.update_in(cx, |view, window, cx| view.open_library(id, window, cx));
    click("PushButton mix", cx);
    assert_eq!(library(id, cx).kind, LibraryKind::Movies, "asks first");
    let question = cx.debug_bounds("dialog-0").expect("the question");
    let confirm = question.bottom_right() - gpui_kit::point(gpui_kit::px(50.), gpui_kit::px(32.));
    cx.simulate_click(confirm, Modifiers::none());
    wait(cx, "it is mixed", move |_, cx| LibraryData::global(cx).libraries()[0].kind == LibraryKind::Mixed);
    assert_eq!(cx.update(|_, cx| shows(cx)), Some((2, 0)), "no title changes");
    assert_eq!(library(id, cx).kind, LibraryKind::Mixed);
    assert!(cx.debug_bounds("PushButton mix").is_none(), "there is no way back");
}

#[track_caller]
pub fn wait_for(selector: &'static str, cx: &mut VisualTestContext) {
    for _ in 0..500 {
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
        if cx.debug_bounds(selector).is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("never shown: {selector}");
}

#[gpui_kit::test]
fn the_menu_opens_one_settings_window(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies", cx);
    cx.dispatch_action(OpenSettings);
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2);
}

#[gpui_kit::test]
fn the_user_decides_when_libraries_are_scanned(cx: &mut TestAppContext) {
    let (_, main) = start("lib/movies", cx);
    let (view, cx) = open(main);
    show(&view, Group::System, cx);
    // The hints may take several lines, and the last choice of the interval stands at the right end.
    let mut click = |row| {
        let bounds = cx.debug_bounds(row).unwrap();
        cx.simulate_click(gpui_kit::point(bounds.right() - gpui_kit::px(18.), bounds.center().y), Modifiers::none());
        cx.run_until_parked();
    };
    click("row settings.watch_folders");
    click("row settings.scan_interval");
    let scan = settings(cx).scan;
    assert_eq!((scan.watch_folders, scan.interval), (false, ScanInterval::Daily));
}

#[gpui_kit::test]
fn sources_are_put_in_order_one_by_one(cx: &mut TestAppContext) {
    let (_, main) = start("lib/movies", cx);
    let (view, cx) = open(main);
    show(&view, Group::Sources, cx);
    assert_eq!(settings(cx).scrape.movie_providers, [Provider::Tmdb]);

    // The last control adds a source: none, TMDB, TheTVDB.
    click_end("row settings.movie_source", 30., cx);
    cx.simulate_keystrokes("down down down enter");
    assert_eq!(settings(cx).scrape.movie_providers, [Provider::Tmdb, Provider::Tvdb]);

    // The same control now takes it out again.
    click_end("row settings.movie_source", 30., cx);
    cx.simulate_keystrokes("down enter");
    assert_eq!(settings(cx).scrape.movie_providers, [Provider::Tmdb]);

    click_end("row settings.main_rating", 30., cx);
    cx.simulate_keystrokes("down down enter");
    assert_eq!(settings(cx).scrape.main_rating, Some(Provider::Imdb));
}

#[gpui_kit::test]
fn a_library_chooses_a_rename_profile_and_loses_it_when_that_is_deleted(cx: &mut TestAppContext) {
    let (_, main) = start("lib/movies", cx);
    let (view, cx) = open(main);
    let before = settings(cx).default_profile;
    view.update_in(cx, |view, window, cx| view.show(Goal::RulesOf(SERIES), window, cx));
    show(&view, Group::Renaming, cx);

    click("PushButton add-profile", cx);
    // The name has the focus.
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("Plain");
    let row = cx.debug_bounds("row settings.unwanted_files").unwrap();
    cx.simulate_click(gpui_kit::point(row.center().x, row.bottom() - gpui_kit::px(24.)), Modifiers::none());
    cx.simulate_input("*.txt, , sample?.url ");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let profiles = settings(cx).rename_profiles;
    assert_eq!((profiles.len(), profiles[0].name.as_str()), (1, "Plain"));
    assert_eq!(profiles[0].templates.unwanted_files, ["*.txt", "sample?.url"]);
    assert_eq!(profiles[0].templates.movie_file, before.templates.movie_file, "it starts as a copy");
    assert_eq!(settings(cx).default_profile, before);
    assert_eq!(library(SERIES, cx).rename_profile, Some(profiles[0].id));
    assert_eq!((library(SERIES, cx).profile, library(MOVIES, cx).rename_profile), (None, None));

    // The default again, and back.
    let choose = |keys: &'static str, cx: &mut VisualTestContext| {
        let name = cx.debug_bounds("PushButton add-profile").unwrap();
        cx.simulate_click(gpui_kit::point(name.left() - gpui_kit::px(20.), name.center().y), Modifiers::none());
        cx.run_until_parked();
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
    };
    choose("down enter", cx);
    assert_eq!(library(SERIES, cx).rename_profile, None);
    assert!(cx.debug_bounds("profile-name").is_none());
    choose("down down enter", cx);
    assert_eq!(library(SERIES, cx).rename_profile, Some(profiles[0].id));

    click("PushButton delete-profile", cx);
    assert_eq!(settings(cx).rename_profiles.len(), 1, "asks first");
    let question = cx.debug_bounds("dialog-0").expect("the question");
    let confirm = question.bottom_right() - gpui_kit::point(gpui_kit::px(50.), gpui_kit::px(32.));
    cx.simulate_click(confirm, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(settings(cx).rename_profiles, []);
    assert_eq!(library(SERIES, cx).rename_profile, None);
    assert_eq!(settings(cx).default_profile, before, "the default never got the texts of the profile");
}
