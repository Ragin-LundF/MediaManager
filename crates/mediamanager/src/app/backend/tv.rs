//! Everything about one show, loaded when its page asks. In demo mode it is invented.

use std::collections::HashMap;

use gpui_kit::{App, AppContext as _, Global, Task};
use mm_app::{Error, Result, Saved, ShowDetail};
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{EpisodeId, MediaFileId, SeasonId, ShowId};
use mm_domain::rows::EpisodeRow;
use mm_domain::tv::{Episode, Season, Show};

use super::Backend;
use crate::app::demo;

/// The shows of all seasons that were on screen: `mm-app` cannot tell the show of a season.
#[derive(Default)]
struct SeasonOwners(HashMap<SeasonId, ShowId>);

impl Global for SeasonOwners {}

/// `None` when it was removed.
pub fn show(id: ShowId, cx: &App) -> Task<Result<Option<ShowDetail>>> {
    let app = Backend::app(cx);
    cx.spawn(async move |cx| {
        let detail = match app {
            Some(app) => app.show(id).await?,
            None => cx.update(|cx| demo::tv::show(id, cx)),
        };
        if let Some(detail) = &detail {
            let owners = detail.seasons.iter().map(|season| (season.id, id));
            cx.update(|cx| cx.default_global::<SeasonOwners>().0.extend(owners));
        }
        Ok(detail)
    })
}

/// The show of a season that came with [`show`] before. `None` when it was removed.
pub fn show_of_season(id: SeasonId, cx: &App) -> Task<Result<Option<ShowDetail>>> {
    let owner = cx.try_global::<SeasonOwners>().and_then(|owners| owners.0.get(&id).copied());
    owner.map_or(Task::ready(Ok(None)), |owner| show(owner, cx))
}

/// By number, specials first; those without a number come last.
pub fn episodes(show: ShowId, cx: &App) -> Task<Result<Vec<EpisodeRow>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.episodes(show).await }),
        None => Task::ready(Ok(demo::tv::episodes(show, cx))),
    }
}

/// `None` when it was removed.
pub fn episode(id: EpisodeId, cx: &App) -> Task<Result<Option<Episode>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.episode(id).await }),
        None => Task::ready(Ok(demo::tv::episode(id, cx))),
    }
}

/// The episodes that are in the same video as the one before them in `rows`.
// shortcut: where no image tells, it loads the episodes one by one; drop this when `EpisodeRow` names its video.
pub fn joined_episodes(rows: &[EpisodeRow], cx: &App) -> Task<Result<Vec<EpisodeId>>> {
    let (mut joined, mut unclear) = (Vec::new(), Vec::new());
    for pair in rows.windows(2).filter(|pair| pair.iter().all(|row| row.has_video)) {
        match (pair[0].thumb, pair[1].thumb) {
            (Some(first), Some(second)) if first.file_id == second.file_id => joined.push(pair[1].id),
            (Some(_), Some(_)) => {}
            _ => unclear.push((pair[0].id, pair[1].id)),
        }
    }
    let Some(app) = Backend::app(cx) else { return Task::ready(Ok(joined)) };
    cx.background_spawn(async move {
        let mut last: Option<(EpisodeId, Option<MediaFileId>)> = None;
        for (first, second) in unclear {
            let before = match last {
                Some((id, video)) if id == first => video,
                _ => app.episode(first).await?.and_then(|episode| video_of(&episode.files)),
            };
            let video = app.episode(second).await?.and_then(|episode| video_of(&episode.files));
            if video.is_some() && video == before {
                joined.push(second);
            }
            last = Some((second, video));
        }
        Ok(joined)
    })
}

fn video_of(files: &[MediaFile]) -> Option<MediaFileId> {
    files.iter().find(|file| file.role == FileRole::Video && !file.missing).map(|file| file.id)
}

/// Stores what differs between the two, like [`super::save_movie`].
pub fn save_show(before: Show, after: Show, cx: &App) -> Task<Result<Saved<Show>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.save_show(before, after).await }),
        None => Task::ready(Err(Error::Internal)),
    }
}

pub fn save_season(before: Season, after: Season, cx: &App) -> Task<Result<Saved<Season>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.save_season(before, after).await }),
        None => Task::ready(Err(Error::Internal)),
    }
}

pub fn save_episode(before: Episode, after: Episode, cx: &App) -> Task<Result<Saved<Episode>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.save_episode(before, after).await }),
        None => Task::ready(Err(Error::Internal)),
    }
}
