//! Offline libraries: one is kept up to date by this app, others open in a process of their own.

use std::path::{Path, PathBuf};
use std::process::Command;

use gpui_kit::App;
use mm_domain::jobs::JobKind;

use super::{Backend, Opened, has_ended, prepare};
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;

/// Opens the offline library in `folder` instead of the library of the app.
pub async fn open_offline(folder: PathBuf) -> mm_app::Result<Opened> {
    let opened = mm_app::App::open_offline(&folder)?;
    let data = opened.0.folder().to_owned();
    prepare(opened, data).await
}

/// From now on the library is kept in this folder, too. What is in it is replaced. The first images are on their way
/// when this ends.
pub async fn accept_offline_folder(folder: PathBuf, cx: &mut gpui_kit::AsyncApp) -> mm_app::Result<()> {
    let Some(app) = cx.update(|cx| Backend::app(cx)) else { return Ok(()) };
    let folder = app.accept_offline_folder(folder).await?;
    cx.update(|cx| {
        stop_updates(cx);
        cx.global_mut::<SettingsModel>().0.offline.folder = Some(folder.clone());
    });
    app.update_offline_library(folder);
    Ok(())
}

/// Ends the jobs that write to the offline library.
pub fn stop_updates(cx: &App) {
    let Some(app) = Backend::app(cx) else { return };
    let jobs = LibraryData::global(cx).jobs().iter();
    for job in jobs.filter(|job| job.progress.kind == JobKind::Offline && !has_ended(job)) {
        app.cancel_job(job.progress.id);
    }
}

/// Starts this program once more, with the offline library in `folder`. Both run side by side.
///
/// # Errors
/// The system does not start it.
pub fn start_offline(folder: &Path) -> std::io::Result<()> {
    if cfg!(test) {
        // This program would be all tests once more.
        return Ok(());
    }
    let mut child = Command::new(std::env::current_exe()?).arg("--offline").arg(folder).spawn()?;
    // Somebody has to take note of its end, or the system keeps it in its lists.
    std::thread::spawn(move || child.wait());
    Ok(())
}
