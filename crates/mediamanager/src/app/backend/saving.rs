//! Saves settings and looks a moment after they change.

use std::io::Write as _;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, AppContext as _, Subscription};
use mm_app::LOOKS_FILE;
use serde_json::Value;

use super::{Backend, error_text};
use crate::app::library_look::Looks;
use crate::app::settings_model::SettingsModel;
use crate::ui::widgets::problem_anywhere;

/// A slider changes many times in a row.
const PAUSE: Duration = Duration::from_millis(300);

/// The looks of the last start, or the first ones. Keeps a copy of the file if something in it could not be read, as the
/// next save would lose it.
pub fn read_looks(folder: &Path) -> Looks {
    let file = folder.join(LOOKS_FILE);
    let Ok(content) = std::fs::read(&file) else { return Looks::default() };
    let old: Value = serde_json::from_slice(&content).unwrap_or_default();
    let looks = serde_json::from_value(old.clone()).unwrap_or_else(|error| {
        tracing::warn!(%error, "looks not readable as a whole, keeping what is");
        readable_looks(&old).unwrap_or_default()
    });
    let is_complete = old.is_object() && serde_json::to_value(&looks).is_ok_and(|new| holds(&new, &old));
    if !is_complete && let Err(error) = std::fs::copy(&file, folder.join(format!("{LOOKS_FILE}.bak"))) {
        tracing::warn!(%error, "no copy of the looks");
    }
    looks
}

/// One part that cannot be read must not take the others with it.
fn readable_looks(old: &Value) -> Option<Looks> {
    let mut parts = old.as_object()?.clone();
    parts.retain(|name, value| serde_json::from_value::<Looks>(serde_json::json!({ name: value })).is_ok());
    serde_json::from_value(parts.into()).ok()
}

/// Whether everything of `old` is in `new`. Numbers may be rounded.
fn holds(new: &Value, old: &Value) -> bool {
    match (new, old) {
        (_, Value::Null) | (Value::Number(_), Value::Number(_)) => true,
        (Value::Object(new), Value::Object(old)) => {
            old.iter().all(|(name, old)| holds(new.get(name).unwrap_or(&Value::Null), old))
        }
        (Value::Array(new), Value::Array(old)) => {
            new.len() == old.len() && new.iter().zip(old).all(|(new, old)| holds(new, old))
        }
        _ => new == old,
    }
}

pub fn observe(cx: &mut App) -> [Subscription; 2] {
    [cx.observe_global::<SettingsModel>(save_settings), cx.observe_global::<Looks>(save_looks)]
}

fn save_settings(cx: &mut App) {
    // Those of an offline library count until it is closed.
    let Some(app) = Backend::app(cx).filter(|app| app.offline_since().is_none()) else { return };
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(PAUSE).await;
        let settings = cx.update(|cx| cx.global::<SettingsModel>().0.clone());
        if let Err(error) = app.save_settings(settings).await {
            tracing::error!(%error, "settings not saved");
            cx.update(|cx| problem_anywhere(error_text(&error), cx));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cannot_be_read_costs_nothing_else_and_is_kept_in_a_copy() {
        let folder = tempfile::tempdir().unwrap();
        let (file, copy) = (folder.path().join(LOOKS_FILE), folder.path().join("looks.json.bak"));
        let whole = serde_json::json!({
            "cover_width": 200.1,
            "libraries": {
                "7": { "layout": "table", "order": { "by": "year", "reversed": true }, "columns": null },
                "8": { "layout": "shelf" },
            },
            "scans": { "7": 5 },
            "views": { "7": [{ "name": "a", "filter": { "text": "t" }, "order": { "by": "year", "reversed": false } }] },
        });
        let read = |json: &Value| {
            std::fs::write(&file, json.to_string()).unwrap();
            serde_json::to_value(read_looks(folder.path())).unwrap()
        };
        let first = read(&whole);
        assert!(!copy.exists(), "nothing was left out");
        assert_eq!(first["views"]["7"][0]["name"], "a");

        for (part, broken) in [("/libraries/8/layout", "/libraries/8"), ("/views/7/0/order", "/views/7/0")] {
            let mut json = whole.clone();
            *json.pointer_mut(part).unwrap() = "from the future".into();
            let mut read = read(&json);
            assert_eq!(std::fs::read_to_string(&copy).unwrap(), json.to_string());
            std::fs::remove_file(&copy).unwrap();
            assert_eq!(read.pointer(broken), None);
            // Everything else is as it was.
            let mut rest = first.clone();
            for value in [&mut read, &mut rest] {
                let (parent, name) = broken.rsplit_once('/').unwrap();
                match value.pointer_mut(parent).unwrap() {
                    Value::Object(parts) => drop(parts.remove(name)),
                    list => *list = Value::Null,
                }
            }
            assert_eq!(read, rest);
        }
        let mut json = whole.clone();
        json["scans"] = "broken".into();
        assert_eq!(read(&json)["libraries"], first["libraries"]);
        std::fs::write(&file, "no json").unwrap();
        assert_eq!(read_looks(folder.path()), Looks::default());
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "no json");
    }
}
