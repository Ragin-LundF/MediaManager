//! What deleted videos leave behind.

use gpui_kit::{App, AppContext as _, Task};
use mm_app::{Leftover, Leftovers, Look, Result};
use mm_domain::ids::LibraryId;

use super::Backend;
use crate::app::demo;

/// Looks through the folders of these libraries; `None` when `look` was cancelled.
pub fn find_leftovers(libraries: Vec<LibraryId>, look: Look, cx: &App) -> Task<Result<Option<Leftovers>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.find_leftovers(libraries, look).await }),
        None => demo::cleanup::leftovers(&libraries, cx),
    }
}

/// Those that are still there.
pub fn remaining_leftovers(leftovers: Vec<Leftover>, cx: &App) -> Task<Result<Vec<Leftover>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.remaining_leftovers(leftovers).await }),
        None => Task::ready(Ok(leftovers)),
    }
}
