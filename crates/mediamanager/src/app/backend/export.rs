//! Lists of titles in files of the user.

use std::path::PathBuf;

use gpui_kit::{App, AppContext as _, Task};
use mm_app::{Error, Result};
use mm_domain::ids::{ItemRef, LibraryId};

use super::Backend;
use crate::app::export::Format;

/// Writes these titles of a library to `target`, in this order, and tells how many there were.
pub fn export(
    library: LibraryId,
    items: Task<Vec<ItemRef>>,
    heading: String,
    format: Format,
    target: PathBuf,
    cx: &App,
) -> Task<Result<usize>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Err(Error::Internal)) };
    cx.background_spawn(async move {
        let titles = app.listed_titles(library, items.await).await?;
        let content = format.render(&heading, &titles).map_err(|error| {
            tracing::error!(%error, "the list cannot be written as text");
            Error::Internal
        })?;
        app.write_list(target, content).await?;
        Ok(titles.len())
    })
}
