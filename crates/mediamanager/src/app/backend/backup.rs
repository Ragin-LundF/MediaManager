//! Backups of all data, and the way back.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Task};
use mm_app::{BackupFacts, Error, Restored, Result, WeeklyBackup};

use super::{Backend, saving};
use crate::app::i18n::t;
use crate::app::settings_model::SettingsModel;
use crate::ui::widgets::{problem_anywhere, toast_anywhere};

/// Also with changes that are not saved yet.
pub fn back_up(target: PathBuf, cx: &mut App) -> Task<Result<()>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Err(Error::Internal)) };
    saving::flush(cx);
    let settings = cx.global::<SettingsModel>().0.clone();
    cx.background_spawn(async move {
        app.save_settings(settings).await?;
        app.back_up(target).await
    })
}

pub fn read_backup(source: PathBuf, cx: &App) -> Task<Result<BackupFacts>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Err(Error::Internal)) };
    cx.background_spawn(async move { app.read_backup(source).await })
}

/// Newest first.
pub fn weekly_backups(cx: &App) -> Task<Result<Vec<WeeklyBackup>>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Ok(Vec::new())) };
    cx.background_spawn(async move { app.weekly_backups().await })
}

/// It takes the place of all data when the app starts the next time.
pub fn accept_backup(cx: &App) -> Task<Result<()>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Err(Error::Internal)) };
    cx.background_spawn(async move { app.accept_backup().await })
}

/// Says after the start what came of a backup.
pub fn tell_restored(cx: &mut App) {
    let restored = Backend::app(cx).and_then(|app| Arc::as_ref(&app).restored());
    match restored {
        Some(Restored::Done) => toast_anywhere(t("backup.restored"), cx),
        Some(Restored::Failed) => problem_anywhere(t("backup.not_restored"), cx),
        None => {}
    }
}
