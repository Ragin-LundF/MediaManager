//! All data of the app into one file, and back.

use gpui_kit::{App, PathPromptOptions, Window};
use mm_app::BackupFacts;
use time::OffsetDateTime;

use crate::app::backend::{self, Backend, error_text};
use crate::app::i18n::{number, t, tr};
use crate::ui::settings::row::SettingRow;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::{confirm, toast, toast_problem};

pub fn back_up_row(cx: &App) -> SettingRow {
    let button = PushButton::new("back-up", t("settings.backup_do")).hint(only_demo(cx)).on_click(|_, window, cx| {
        back_up(window, cx);
    });
    SettingRow::new("settings.backup").detail(t("settings.backup_text")).control(button)
}

pub fn restore_row(cx: &App) -> SettingRow {
    let button = PushButton::new("restore", t("settings.restore_do")).hint(only_demo(cx)).on_click(|_, window, cx| {
        restore(window, cx);
    });
    SettingRow::new("settings.restore").detail(t("settings.restore_text")).control(button)
}

fn only_demo(cx: &App) -> Option<&'static str> {
    Backend::app(cx).is_none().then(|| t("command.demo"))
}

fn back_up(window: &mut Window, cx: &mut App) {
    let day = OffsetDateTime::now_utc().date();
    let folder = std::env::home_dir().unwrap_or_default();
    let place = cx.prompt_for_new_path(&folder, Some(&format!("MediaManager {day}.backup")));
    window
        .spawn(cx, async move |cx| {
            // No answer means the same as cancelling.
            let Some(target) = place.await.ok().and_then(Result::ok).flatten() else { return };
            let Ok(writing) = cx.update(|_, cx| backend::back_up(target, cx)) else { return };
            let written = writing.await;
            let _ = cx.update(|window, cx| match written {
                Ok(()) => toast(t("backup.done"), window, cx),
                Err(error) => toast_problem(error_text(&error), window, cx),
            });
        })
        .detach();
}

fn restore(window: &mut Window, cx: &mut App) {
    let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
    let chosen = cx.prompt_for_paths(options);
    window
        .spawn(cx, async move |cx| {
            let chosen = chosen.await.ok().and_then(Result::ok).flatten();
            let Some(source) = chosen.and_then(|paths| paths.into_iter().next()) else { return };
            let Ok(reading) = cx.update(|_, cx| backend::read_backup(source, cx)) else { return };
            let read = reading.await;
            let _ = cx.update(|window, cx| match read {
                Ok(facts) => ask(facts, window, cx),
                Err(error) => toast_problem(error_text(&error), window, cx),
            });
        })
        .detach();
}

fn ask(facts: BackupFacts, window: &mut Window, cx: &mut App) {
    let BackupFacts { libraries, movies, shows, commands } = facts;
    let counts = [libraries, movies, shows, commands].map(number);
    let facts = [("libraries", &counts[0] as _), ("movies", &counts[1] as _), ("shows", &counts[2] as _)];
    let mut text = format!("{}\n{}", tr("backup.facts", &facts), t("backup.consequences"));
    if commands > 0 {
        text = format!("{text}\n{}", tr("backup.commands", &[("n", &counts[3])]));
    }
    confirm(t("backup.restore_title"), text, t("backup.restore_now"), true, accept, window, cx);
}

fn accept(window: &mut Window, cx: &mut App) {
    let accepting = backend::accept_backup(cx);
    window
        .spawn(cx, async move |cx| {
            let accepted = accepting.await;
            let _ = cx.update(|window, cx| match accepted {
                Ok(()) => backend::restart(cx),
                Err(error) => toast_problem(error_text(&error), window, cx),
            });
        })
        .detach();
}
