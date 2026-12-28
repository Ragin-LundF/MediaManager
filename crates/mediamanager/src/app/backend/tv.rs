//! Everything about one show, loaded when its page asks. In demo mode it is invented.

use gpui_kit::{App, AppContext as _, Task};
use mm_app::{EpisodeChanges, Error, Files, OrderChoice, Result, Saved, ShowDetail};
use mm_domain::ids::{EpisodeId, ItemRef, SeasonId, ShowId};
use mm_domain::jobs::ItemError;
use mm_domain::rows::EpisodeRow;
use mm_domain::tv::{AlternativeOrder, Episode, EpisodeNumber, Season, Show};

use super::Backend;
use crate::app::demo;

/// `None` when it was removed.
pub fn show(id: ShowId, cx: &App) -> Task<Result<Option<ShowDetail>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.show(id).await }),
        None => Task::ready(Ok(demo::tv::show(id, cx))),
    }
}

/// The show that a season or an episode belongs to. `None` when it was removed.
pub fn show_of(item: ItemRef, cx: &App) -> Task<Result<Option<ShowId>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.show_of(item).await }),
        None => Task::ready(Ok(demo::tv::show_of(item))),
    }
}

pub fn show_of_season(id: SeasonId, cx: &App) -> Task<Result<Option<ShowDetail>>> {
    let owner = show_of(ItemRef::Season(id), cx);
    cx.spawn(async move |cx| match owner.await? {
        Some(owner) => cx.update(|cx| show(owner, cx)).await,
        None => Ok(None),
    })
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

/// Gives the file of `from` to the episode that has none.
pub fn assign_episode(missing: EpisodeId, from: EpisodeId, files: Files, cx: &App) -> Task<Result<Vec<ItemError>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(app.assign_episode(missing, from, files)),
        None => Task::ready(Err(Error::Internal)),
    }
}

/// The further orders the source has for the episodes of a show.
pub fn episode_orders(show: ShowId, cx: &App) -> Task<Result<Vec<AlternativeOrder>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(app.episode_orders(show)),
        None => Task::ready(Ok(demo::tv::orders())),
    }
}

/// `shown`: what the user saw of it and agreed to.
pub fn set_episode_order(
    show: ShowId,
    shown: Option<EpisodeChanges>,
    order: OrderChoice,
    files: Files,
    cx: &App,
) -> Task<Result<EpisodeChanges>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(app.set_episode_order(show, shown, order, files)),
        None => Task::ready(Ok(demo::tv::order_changes(show, cx))),
    }
}

/// Makes the files of these episodes the episodes with other numbers.
pub fn renumber_episodes(
    show: ShowId,
    numbers: Vec<(EpisodeId, Vec<EpisodeNumber>)>,
    files: Files,
    cx: &App,
) -> Task<Result<EpisodeChanges>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(app.renumber_episodes(show, numbers, files)),
        None => Task::ready(Err(Error::Internal)),
    }
}

/// Stores what differs between the two, like [`super::save_movie`].
pub fn save_show(before: Show, after: Show, files: Files, cx: &App) -> Task<Result<Saved<Show>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.save_show(before, after, files).await }),
        None => Task::ready(Err(Error::Internal)),
    }
}

pub fn save_season(before: Season, after: Season, files: Files, cx: &App) -> Task<Result<Saved<Season>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.save_season(before, after, files).await }),
        None => Task::ready(Err(Error::Internal)),
    }
}

pub fn save_episode(before: Episode, after: Episode, files: Files, cx: &App) -> Task<Result<Saved<Episode>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.save_episode(before, after, files).await }),
        None => Task::ready(Err(Error::Internal)),
    }
}
