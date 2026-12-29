//! The old tags of MP3 files, which the app keeps when it writes new ones.

use std::time::Duration;

use gpui_kit::{Context, IntoElement, Render, Task, Window};

use crate::app::backend::{self, error_text};
use crate::app::commands;
use crate::app::i18n::{number, size, t, tr};
use crate::ui::settings::row::SettingRow;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::{confirm, toast, toast_problem};

/// A job may write some while the settings are open.
const LOOK_AGAIN: Duration = Duration::from_secs(3);

pub struct TagBackups {
    /// `None` until it is known.
    size: Option<u64>,
    looking: Task<()>,
}

impl TagBackups {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut row = Self { size: None, looking: Task::ready(()) };
        row.look(cx);
        row
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        self.looking = cx.spawn(async move |row, cx| {
            while let Ok(size) = row.update(cx, |_, cx| backend::tag_backup_size(cx)) {
                let size = size.await.ok();
                let _ = row.update(cx, |row: &mut Self, cx| {
                    if row.size != size {
                        row.size = size;
                        cx.notify();
                    }
                });
                cx.background_executor().timer(LOOK_AGAIN).await;
            }
        });
    }

    fn remove(window: &mut Window, cx: &mut Context<Self>) {
        let removing = backend::remove_tag_backups(cx);
        cx.spawn_in(window, async move |row, cx| {
            let removed = removing.await;
            let _ = row.update_in(cx, |row, window, cx| {
                match removed {
                    Ok(kept) => {
                        for (key, runs) in [("tags.backups_kept", kept.needed), ("tags.backups_odd", kept.unreadable)] {
                            if runs > 0 {
                                toast(tr(key, &[("n", &number(runs))]), window, cx);
                            }
                        }
                    }
                    Err(error) => toast_problem(error_text(&error), window, cx),
                }
                row.look(cx);
            });
        })
        .detach();
    }
}

impl Render for TagBackups {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_empty = self.size.is_none_or(|size| size == 0);
        let row = cx.entity().downgrade();
        let remove = PushButton::new("remove-tag-backups", t("tags.backups_remove"))
            .hint(commands::locked(cx).or(is_empty.then(|| t("tags.backups_none"))))
            .on_click(move |_, window, cx| {
                let row = row.clone();
                confirm(
                    t("tags.backups_ask"),
                    t("tags.backups_ask_text"),
                    t("tags.backups_do"),
                    true,
                    move |window, cx| _ = row.update(cx, |_, cx| Self::remove(window, cx)),
                    window,
                    cx,
                );
            });
        let saved = size(self.size.unwrap_or_default());
        SettingRow::new("settings.tag_backups")
            .detail(tr("settings.tag_backups_detail", &[("size", &saved)]))
            .control(remove)
    }
}
