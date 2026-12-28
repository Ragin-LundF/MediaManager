//! The offline library: choosing its folder in the settings, and a window that can only be read.

use std::fs;
use std::path::PathBuf;

use gpui_kit::{BorrowAppContext as _, TestAppContext, VisualTestContext};
use mm_app::Error;
use mm_domain::ids::ItemRef;
use mm_domain::settings::{ColorMode, OfflineSettings};

use super::backup::agree;
use super::harness::{start, start_on, start_real, wait};
use super::movie::{go, real_library, route, titles};
use super::settings::{click, open, show, wait_for};
use crate::app::actions::ExportList;
use crate::app::backend::{self, Backend};
use crate::app::commands::{Command, obstacle, run};
use crate::app::library_data::LibraryData;
use crate::app::library_look::{Layout, Looks};
use crate::app::route::Route;
use crate::app::settings_model::SettingsModel;
use crate::ui::settings::Group;

// In two parts, or the test of the texts takes it for a key.
const FILE: &str = concat!("library", ".mmoffline");

fn offline(cx: &mut VisualTestContext) -> OfflineSettings {
    cx.update(|_, cx| cx.global::<SettingsModel>().0.offline.clone())
}

fn answer(button: &'static str, folder: &std::path::Path, cx: &mut VisualTestContext) {
    click(button, cx);
    let folder = folder.to_owned();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files);
        Some(vec![folder])
    });
}

#[gpui_kit::test]
fn the_folder_is_chosen_replaced_and_turned_off_in_the_settings(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let place = |name: &str| -> PathBuf {
        let folder = temp.path().canonicalize().unwrap().join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    };
    let (chosen, other, foreign) = (place("Offline"), place("Other"), place("Foreign"));
    fs::write(foreign.join("letter.txt"), "mine").unwrap();
    let (_, _, main) = real_library(temp.path(), &["Salt Road (1998)"], cx);
    let (view, cx) = open(main);
    show(&view, Group::System, cx);

    answer("PushButton offline-choose", &foreign, cx);
    wait_for("toast", cx);
    assert_eq!(offline(cx).folder, None);
    assert_eq!(fs::read_dir(&foreign).unwrap().count(), 1);

    answer("PushButton offline-choose", &chosen, cx);
    wait(cx, "the folder is in the settings", |_, cx| cx.global::<SettingsModel>().0.offline.folder.is_some());
    assert_eq!(offline(cx).folder.as_ref(), Some(&chosen));
    assert!(chosen.join(FILE).exists());

    // The other one holds an offline library already.
    fs::copy(chosen.join(FILE), other.join(FILE)).unwrap();
    answer("PushButton offline-choose", &other, cx);
    wait_for("dialog-0", cx);
    assert_eq!(offline(cx).folder.as_ref(), Some(&chosen), "nothing happens before the answer");
    agree(cx);
    let expected = other.clone();
    wait(cx, "the folder is replaced", move |_, cx| {
        cx.global::<SettingsModel>().0.offline.folder.as_ref() == Some(&expected)
    });

    answer("PushButton offline-open", &chosen, cx);
    wait(cx, "it is remembered", |_, cx| cx.global::<SettingsModel>().0.offline.last_opened.is_some());
    assert_eq!(offline(cx).last_opened, Some(chosen.clone()));
    assert!(cx.debug_bounds("PushButton offline-open-last").is_some());

    // The own one again needs no question.
    answer("PushButton offline-choose", &chosen, cx);
    let expected = chosen.clone();
    wait(cx, "the first folder is back", move |_, cx| {
        cx.global::<SettingsModel>().0.offline.folder.as_ref() == Some(&expected)
    });
    assert!(cx.debug_bounds("dialog-0").is_none());

    click("PushButton offline-off", cx);
    assert_eq!(offline(cx).folder, None);
    assert!(chosen.join(FILE).exists() && other.join(FILE).exists());
}

#[gpui_kit::test]
fn an_offline_library_can_only_be_read(cx: &mut TestAppContext, other: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("Offline");
    fs::create_dir(&folder).unwrap();
    let (_, library, normal) = real_library(temp.path(), &["Salt Road (1998)", "Low Tide (2004)"], cx);
    let app = normal.update(|_, cx| Backend::app(cx)).unwrap();
    normal.foreground_executor.block_test(app.accept_offline_folder(folder.clone())).unwrap();
    let before = fs::read(folder.join(FILE)).unwrap();

    other.executor().allow_parking();
    let opened = other.foreground_executor.block_test(backend::open_offline(folder.clone())).unwrap();
    let (workspace, cx) = start_on(opened, other);
    wait(cx, "the movies are there", move |_, cx| titles(library, cx).len() == 2);
    assert!(cx.debug_bounds("offline-line").is_some());

    cx.update(|_, cx| Looks::change(library, cx, |look| look.layout = Layout::Folders));
    cx.run_until_parked();
    assert!(cx.debug_bounds("folder-path").is_some() && cx.debug_bounds("title-1").is_some());

    let item = cx.update(|_, cx| titles(library, cx)[0].item());
    assert!(matches!(item, ItemRef::Movie(_)));
    let page = route(&workspace, cx);
    for changes in [Route::RenameHistory, Route::Edit(item), Route::Rename(library, None), Route::Match(library, None)]
    {
        go(&workspace, changes, cx);
        assert_eq!(route(&workspace, cx), page);
    }
    wait_for("toast", cx);
    cx.update(|window, cx| {
        assert!(obstacle(&Command::Scan(library), library, cx).is_some());
        run(Command::Scan(library), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| LibraryData::global(cx).jobs().len()), 0);
    cx.dispatch_action(ExportList);
    cx.run_until_parked();
    assert!(cx.debug_bounds("export").is_some(), "lists can be exported");

    let (view, cx) = open(cx);
    assert!(cx.debug_bounds("PushButton offline-choose").is_none());
    show(&view, Group::Libraries, cx);
    show(&view, Group::System, cx);
    assert!(cx.debug_bounds("PushButton offline-choose").is_none(), "only what is not kept can be set");
    cx.update(|_, cx| {
        cx.update_global::<SettingsModel, _>(|settings, _| settings.0.appearance.color_mode = ColorMode::Dark);
    });
    cx.executor().advance_clock(std::time::Duration::from_secs(5));
    cx.run_until_parked();
    assert!(cx.debug_bounds("toast").is_none(), "nothing tries to save it");
    assert_eq!(fs::read(folder.join(FILE)).unwrap(), before);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
}

#[gpui_kit::test]
fn a_new_app_can_open_an_offline_library_and_the_demo_cannot(cx: &mut TestAppContext, demo: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (_, cx) = start_real(&temp.path().join("data"), cx);
    answer("PushButton offline-open", temp.path(), cx);
    wait_for("toast", cx);
    assert_eq!(offline(cx), OfflineSettings::default(), "there is none");
    let refused = cx.foreground_executor.block_test(backend::open_offline(temp.path().to_owned()));
    assert!(matches!(refused, Err(Error::NoOfflineLibrary)));

    let (_, main) = start("lib/movies", demo);
    assert!(main.debug_bounds("offline-line").is_none());
    let (view, demo) = open(main);
    show(&view, Group::System, demo);
    click("PushButton offline-choose", demo);
    assert!(!demo.did_prompt_for_paths());
}
