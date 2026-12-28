//! Ends the app without losing anything: a job finishes the item it works on, and changes that wait are saved.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, AppContext as _};

use super::{Backend, saving};
use crate::app::log;

/// One item can be a large image on a slow network drive.
const LIMIT: Duration = Duration::from_secs(30);
/// When the system ends the app, it does not wait for long.
const SYSTEM_LIMIT: Duration = Duration::from_secs(3);

/// Closes the windows at once and quits as soon as nothing is in work any more.
pub fn quit(cx: &mut App) {
    if !cx.has_global::<Backend>() {
        cx.quit();
        return;
    }
    if std::mem::replace(&mut cx.global_mut::<Backend>().is_quitting, true) {
        return;
    }
    // Deferred: during dispatch the window is leased and cannot be updated.
    cx.defer(|cx| {
        for window in cx.windows() {
            let _ = window.update(cx, |_, window, _| window.remove_window());
        }
        // After the pages are gone, because some save what they hold then.
        cx.spawn(async move |cx| {
            let app = cx.update(|cx| {
                saving::flush(cx);
                Arc::clone(&cx.global::<Backend>().app)
            });
            if !cx.background_spawn(async move { app.finish(LIMIT) }).await {
                tracing::warn!("quitting although something is still in work");
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// For a quit that does not come from the app itself: the Dock, or the end of the session.
pub fn observe(cx: &mut App) {
    cx.on_app_quit(|cx| {
        saving::flush(cx);
        let app = Arc::clone(&cx.global::<Backend>().app);
        // Runs when all pages have saved what they hold, and blocks: GPUI does not wait long for a future.
        async move {
            if !app.finish(SYSTEM_LIMIT) {
                tracing::warn!("the system ends the app although something is still in work");
            }
            log::flush();
        }
    })
    .detach();
}
