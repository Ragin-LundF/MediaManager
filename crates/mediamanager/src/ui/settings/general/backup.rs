//! All data of the app into one file, and back.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{
    App, Context, IntoElement, ParentElement as _, PathPromptOptions, Render, Styled as _, Task, Window, div, px,
};
use mm_app::{BackupFacts, WeeklyBackup};
use time::OffsetDateTime;

use crate::app::backend::{self, Backend, error_text};
use crate::app::i18n::{moment, number, t, tr};
use crate::ui::settings::edits::{change_settings, settings};
use crate::ui::settings::row::SettingRow;
use crate::ui::widgets::controls::{PushButton, toggle};
use crate::ui::widgets::{confirm, toast, toast_problem};

/// Between two looks for new weekly backups: a folder with three files.
const LOOK_AGAIN: Duration = Duration::from_secs(3);

pub struct BackupRows {
    /// Those the app has made by itself, the last one first; `None` until they are known.
    weekly: Option<Vec<WeeklyBackup>>,
    _looking: Task<()>,
}

impl BackupRows {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let looking = cx.spawn(async move |rows, cx| {
            // The app may make one while the settings are open, and then removes the oldest.
            while let Ok(weekly) = rows.update(cx, |_, cx| backend::weekly_backups(cx)) {
                let weekly = Some(weekly.await.unwrap_or_default());
                let _ = rows.update(cx, |rows: &mut Self, cx| {
                    if rows.weekly != weekly {
                        rows.weekly = weekly;
                        cx.notify();
                    }
                });
                cx.background_executor().timer(LOOK_AGAIN).await;
            }
        });
        Self { weekly: None, _looking: looking }
    }

    fn weekly_row(&self, cx: &App) -> SettingRow {
        let key = "settings.weekly_backup";
        let switch = toggle(key, t(key), settings(cx).weekly_backup, cx)
            .on_change(|on, _, cx| change_settings(cx, |settings| settings.weekly_backup = *on));
        let last = match self.weekly.as_deref() {
            None => String::new(),
            Some([]) => t("backup.weekly_none").to_owned(),
            Some([last, ..]) => tr("backup.weekly_last", &[("time", &moment(last.time))]),
        };
        SettingRow::new(key).detail(format!("{}\n{last}", t("settings.weekly_backup_text"))).control(switch)
    }

    fn restore_row(&self, cx: &App) -> SettingRow {
        let button = PushButton::new("restore", t("settings.restore_do"))
            .hint(only_demo(cx))
            .on_click(|_, window, cx| choose(window, cx));
        let row = SettingRow::new("settings.restore").detail(t("settings.restore_text")).control(button);
        let weekly = self.weekly.as_deref().unwrap_or_default();
        if weekly.is_empty() {
            return row;
        }
        let weekly = weekly.iter().enumerate().map(|(index, WeeklyBackup { path, time })| {
            let path = path.clone();
            PushButton::new(("restore-weekly", index), tr("backup.weekly_restore", &[("time", &moment(*time))]))
                .quiet()
                .on_click(move |_, window, cx| restore(path.clone(), window, cx))
        });
        row.below(div().flex().flex_wrap().gap(px(8.)).children(weekly))
    }
}

impl Render for BackupRows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().child(back_up_row(cx)).child(self.weekly_row(cx)).child(self.restore_row(cx))
    }
}

fn back_up_row(cx: &App) -> SettingRow {
    let button = PushButton::new("back-up", t("settings.backup_do")).hint(only_demo(cx)).on_click(|_, window, cx| {
        back_up(window, cx);
    });
    SettingRow::new("settings.backup").detail(t("settings.backup_text")).control(button)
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

fn choose(window: &mut Window, cx: &mut App) {
    let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
    let chosen = cx.prompt_for_paths(options);
    window
        .spawn(cx, async move |cx| {
            let chosen = chosen.await.ok().and_then(Result::ok).flatten();
            let Some(source) = chosen.and_then(|paths| paths.into_iter().next()) else { return };
            let _ = cx.update(|window, cx| restore(source, window, cx));
        })
        .detach();
}

fn restore(source: PathBuf, window: &mut Window, cx: &mut App) {
    let reading = backend::read_backup(source, cx);
    window
        .spawn(cx, async move |cx| {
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
