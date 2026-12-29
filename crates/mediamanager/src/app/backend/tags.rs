//! Tags in MP3 files.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui_kit::{App, AppContext as _, Task};
use mm_app::{Error, KeptBackups, Result, TagRun, TagWrites};
use mm_domain::ids::{AlbumId, TrackId};

use super::Backend;
use crate::app::demo;

/// What writing would change in the files of an album, or of some of its tracks; `None` when it was cancelled.
pub fn preview_tags(
    album: AlbumId,
    tracks: Option<Arc<[TrackId]>>,
    cancel: Arc<AtomicBool>,
    cx: &App,
) -> Task<Result<Option<TagWrites>>> {
    match Backend::app(cx) {
        Some(app) => {
            let tracks = tracks.map(|tracks| tracks.to_vec());
            cx.background_spawn(async move { app.preview_tags(album, tracks, cancel).await })
        }
        None => demo::tags::preview(album, tracks.as_ref(), cx),
    }
}

/// What was written into the files of an album, or into all, newest first.
pub fn tag_runs(album: Option<AlbumId>, cx: &App) -> Task<Result<Vec<TagRun>>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Ok(demo::tags::runs(album, cx))) };
    cx.background_spawn(async move { app.tag_runs(album).await })
}

pub fn tag_backup_size(cx: &App) -> Task<Result<u64>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Ok(0)) };
    cx.background_spawn(async move { app.tag_backup_size().await })
}

/// Gives those that stay.
pub fn remove_tag_backups(cx: &App) -> Task<Result<KeptBackups>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Err(Error::Internal)) };
    cx.background_spawn(async move { app.remove_tag_backups().await })
}
