use std::time::Duration;

use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, point, px};
use mm_app::Restored;

use super::harness::{start_real, wait};
use super::movie::{real_library, titles};
use super::settings::{click, open, show, wait_for};
use crate::app::backend::Backend;
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;
use crate::ui::settings::Group;

/// Clicks the main button of a question, at its lower right.
pub fn agree(cx: &mut VisualTestContext) {
    wait_for("dialog-0", cx);
    settle(cx);
    let question = cx.debug_bounds("dialog-0").unwrap();
    cx.simulate_click(question.bottom_right() - point(px(60.), px(35.)), Modifiers::none());
}

/// Until a question has slid in or out.
pub fn settle(cx: &mut VisualTestContext) {
    let mut before = None;
    loop {
        std::thread::sleep(Duration::from_millis(50));
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let now = Some(cx.debug_bounds("dialog-0"));
        if std::mem::replace(&mut before, now) == now {
            return;
        }
    }
}

#[gpui_kit::test]
fn a_backup_is_written_and_restored_after_a_question(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let (_, library, main) = real_library(temp.path(), &["Salt Road (1998)"], cx);
    let app = main.update(|_, cx| Backend::app(cx)).unwrap();
    let (view, cx) = open(main);
    show(&view, Group::System, cx);
    let backup = temp.path().join("mine.backup");
    click("PushButton back-up", cx);
    cx.simulate_new_path_selection(|_| Some(backup.clone()));
    wait(cx, "the backup is there", |_, _| backup.exists());

    cx.foreground_executor.block_test(app.remove_library(library)).unwrap();
    wait(cx, "the library is gone", move |_, cx| titles(library, cx).is_empty());
    let choose = |file: &'static str, cx: &mut VisualTestContext| {
        click("PushButton restore", cx);
        cx.simulate_path_prompt_response(|options| {
            assert!(options.files && !options.directories);
            Some(vec![temp.path().join(file)])
        });
    };
    choose("data/library.db-shm", cx);
    wait_for("toast", cx);
    assert!(cx.debug_bounds("dialog-0").is_none(), "that is no backup");
    choose("mine.backup", cx);
    wait_for("dialog-0", cx);
    assert!(!data.join("restore").exists(), "nothing happens before the answer");
    agree(cx);
    // The window closes, so nothing can be asked of it any more.
    for _ in 0..500 {
        cx.run_until_parked();
        if cx.windows().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(cx.windows().is_empty() && data.join("restore/library.db").exists(), "it waits for the next start");
}

#[gpui_kit::test]
fn the_next_start_has_the_restored_data(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let backup = temp.path().join("mine.backup");
    {
        let (app, _) = mm_app::App::open(&data, &temp.path().join("data.config")).unwrap();
        gpui_kit::block_on(async {
            app.back_up(backup.clone()).await.unwrap();
            app.read_backup(backup).await.unwrap();
            app.accept_backup().await.unwrap();
        });
    }
    let (_, cx) = start_real(&data, cx);
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    assert_eq!(app.restored(), Some(Restored::Done));
    cx.update(|_, cx| crate::app::backend::tell_restored(cx));
    wait_for("toast", cx);
    assert_eq!(cx.update(|_, cx| LibraryData::global(cx).libraries().len()), 0);
}

#[gpui_kit::test]
fn a_weekly_backup_is_offered_and_can_be_switched_off(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let auto = data.join("backups/auto");
    std::fs::create_dir_all(&auto).unwrap();
    {
        let (app, _) = mm_app::App::open(&data, &temp.path().join("data.config")).unwrap();
        gpui_kit::block_on(app.back_up(auto.join("weekly-20270115-080000.db"))).unwrap();
    }
    let (_, main) = start_real(&data, cx);
    let (view, cx) = open(main);
    show(&view, Group::System, cx);
    wait_for("PushButton restore-weekly-0", cx);
    click("PushButton restore-weekly-0", cx);
    wait_for("dialog-0", cx);
    cx.simulate_keystrokes("escape");
    settle(cx);

    // Another one is made while the settings are open.
    std::fs::copy(auto.join("weekly-20270115-080000.db"), auto.join("weekly-20270122-080000.db")).unwrap();
    wait(cx, "it is offered as well", |window, _| {
        window.refresh();
        true
    });
    cx.executor().advance_clock(Duration::from_secs(5));
    wait_for("PushButton restore-weekly-1", cx);

    let is_on = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.global::<SettingsModel>().0.weekly_backup);
    assert!(is_on(cx));
    let row = cx.debug_bounds("row settings.weekly_backup").unwrap();
    cx.simulate_click(point(row.right() - px(18.), row.center().y), Modifiers::none());
    cx.run_until_parked();
    assert!(!is_on(cx));
}
