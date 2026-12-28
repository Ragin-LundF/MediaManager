//! Saves settings and looks a moment after they change.

use std::io::Write as _;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, AppContext as _, Subscription};

use super::{Backend, error_text};
use crate::app::library_look::Looks;
use crate::app::settings_model::SettingsModel;
use crate::ui::widgets::toast_anywhere;

/// A slider changes many times in a row.
const PAUSE: Duration = Duration::from_millis(300);
const LOOKS_FILE: &str = "looks.json";

/// The looks of the last start, or the first ones.
pub fn read_looks(folder: &Path) -> Looks {
    let Ok(text) = std::fs::read_to_string(folder.join(LOOKS_FILE)) else { return Looks::default() };
    serde_json::from_str(&text).unwrap_or_else(|error| {
        tracing::warn!(%error, "looks not readable, using the first ones");
        Looks::default()
    })
}

pub fn observe(cx: &mut App) -> [Subscription; 2] {
    [cx.observe_global::<SettingsModel>(save_settings), cx.observe_global::<Looks>(save_looks)]
}

fn save_settings(cx: &mut App) {
    let Some(app) = Backend::app(cx) else { return };
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(PAUSE).await;
        let settings = cx.update(|cx| cx.global::<SettingsModel>().0.clone());
        if let Err(error) = app.save_settings(settings).await {
            tracing::error!(%error, "settings not saved");
            cx.update(|cx| toast_anywhere(error_text(&error), cx));
        }
    });
    // Replaces one that still waits.
    cx.global_mut::<Backend>().saving_settings = Some(task);
}

fn save_looks(cx: &mut App) {
    let Some(folder) = cx.try_global::<Backend>().map(|backend| backend.folder.clone()) else { return };
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(PAUSE).await;
        let looks = cx.update(|cx| serde_json::to_vec_pretty(cx.global::<Looks>()));
        let saved = cx.background_spawn(async move { write(&folder, &looks?) }).await;
        if let Err(error) = saved {
            tracing::warn!(%error, "looks not saved");
        }
    });
    cx.global_mut::<Backend>().saving_looks = Some(task);
}

/// Saves at once what still waits. The settings are stored when [`mm_app::App::finish`] is done.
pub fn flush(cx: &mut App) {
    let backend = cx.global_mut::<Backend>();
    let (settings, looks) = (backend.saving_settings.take(), backend.saving_looks.take());
    let (app, folder) = (Arc::clone(&backend.app), backend.folder.clone());
    if settings.is_some() {
        let saved = app.save_settings(cx.global::<SettingsModel>().0.clone());
        cx.background_spawn(async move {
            if let Err(error) = saved.await {
                tracing::error!(%error, "settings not saved");
            }
        })
        .detach();
    }
    if looks.is_some() {
        let looks = serde_json::to_vec_pretty(cx.global::<Looks>()).map_err(std::io::Error::from);
        if let Err(error) = looks.and_then(|looks| write(&folder, &looks)) {
            tracing::warn!(%error, "looks not saved");
        }
    }
}

/// Replaces the file as a whole, so that a crash leaves the old or the new one.
fn write(folder: &Path, content: &[u8]) -> std::io::Result<()> {
    let temporary = folder.join(format!("{LOOKS_FILE}.new"));
    let mut file = std::fs::File::create(&temporary)?;
    file.write_all(content)?;
    std::fs::rename(temporary, folder.join(LOOKS_FILE))
}
