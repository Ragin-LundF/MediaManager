//! What the rename pages read: a preview and the history.

use std::collections::{HashMap, HashSet};

use gpui_kit::{App, AppContext as _, Task};
use mm_app::Result;
use mm_domain::ids::{EpisodeId, ItemRef, LibraryId, RenameRunId, ShowId};
use mm_domain::rename::{JournaledOperation, RenamePlan, RenameRun};

use super::Backend;
use crate::app::demo;

/// A plan, and the show of every episode in it.
pub struct Planned {
    pub plan: RenamePlan,
    pub shows: HashMap<EpisodeId, ShowId>,
}

pub fn preview(library: LibraryId, items: Vec<ItemRef>, cx: &App) -> Task<Result<Planned>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Ok(demo::rename::preview(&items, cx))) };
    cx.background_spawn(async move {
        let plan = app.preview_rename(library, items).await?;
        let owners = plan.items.iter().flat_map(|item| std::iter::once(item.item).chain(item.also.iter().copied()));
        let mut wanted: HashSet<EpisodeId> = owners
            .filter_map(|owner| match owner {
                ItemRef::Episode(id) => Some(id),
                _ => None,
            })
            .collect();
        let mut shows = HashMap::new();
        if !wanted.is_empty() {
            for show in app.shows(Some(library)).await? {
                for episode in app.episodes(show.id).await? {
                    if wanted.remove(&episode.id) {
                        shows.insert(episode.id, show.id);
                    }
                }
                if wanted.is_empty() {
                    break;
                }
            }
        }
        Ok(Planned { plan, shows })
    })
}

/// What a run did or tried to do, in its order.
pub fn operations(run: RenameRunId, cx: &App) -> Task<Result<Vec<JournaledOperation>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.rename_operations(run).await }),
        None => Task::ready(Ok(demo::rename::operations(run))),
    }
}

/// Newest first.
pub fn runs(cx: &App) -> Task<Result<Vec<RenameRun>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.rename_runs().await }),
        None => Task::ready(Ok(demo::rename::runs())),
    }
}
