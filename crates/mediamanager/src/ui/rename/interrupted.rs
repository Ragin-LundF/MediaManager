//! A rename that the last end of the app cut off.

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogButtonProps;
use gpui_kit::{App, Window};
use mm_domain::rename::RenameRun;

use crate::app::actions::Go;
use crate::app::backend::Backend;
use crate::app::commands;
use crate::app::i18n::{date, number, t, tr};
use crate::app::route::Route;

/// Call once when the library is open; asks in the main window whether to undo what was left unfinished.
pub fn check(cx: &App) {
    let Some(app) = Backend::app(cx) else { return };
    cx.spawn(async move |cx| {
        let runs = app.interrupted_renames().await.inspect_err(|error| tracing::warn!(%error, "history not read"));
        let Ok(runs) = runs else { return };
        if runs.is_empty() {
            return;
        }
        cx.update(|cx| {
            if let Some(window) = cx.windows().first() {
                let _ = window.update(cx, |_, window, cx| ask(runs, window, cx));
            }
        });
    })
    .detach();
}

/// The newest first; an undo of one does not stand in the way of the others.
fn ask(runs: Vec<RenameRun>, window: &mut Window, cx: &mut App) {
    let count: u32 = runs.iter().map(|run| run.item_count).sum();
    let day = runs.first().map_or_default(|run| date(run.started));
    let text = tr("rename.interrupted_text", &[("date", &day), ("n", &number(count as usize))]);
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let runs = runs.clone();
        let buttons =
            DialogButtonProps::default().ok_text(t("common.undo")).cancel_text(t("rename.keep")).show_cancel(true);
        dialog.title(t("rename.interrupted")).description(text.clone()).button_props(buttons).on_ok(
            move |_, window, cx| {
                for run in &runs {
                    commands::undo_rename(run.id, cx);
                }
                window.dispatch_action(Box::new(Go(Route::RenameHistory)), cx);
                true
            },
        )
    });
}
