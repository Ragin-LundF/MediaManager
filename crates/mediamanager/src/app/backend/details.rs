//! Everything about one item, loaded when its page asks. In demo mode it is invented.

use std::collections::HashMap;

use gpui_kit::{App, AppContext as _, Task};
use mm_app::{Error, Files, Result, Saved};
use mm_domain::ids::{ItemRef, MovieId, MovieSetId};
use mm_domain::jobs::ItemError;
use mm_domain::movies::{ListedMovie, Movie, MovieSet};

use super::Backend;
use crate::app::demo;

/// `None` when it was removed.
pub fn movie(id: MovieId, cx: &App) -> Task<Result<Option<Movie>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.movie(id).await }),
        None => Task::ready(Ok(demo::movie::movie(id, cx))),
    }
}

/// Movies of all libraries that are there more than once, with their copies.
pub fn duplicates(cx: &App) -> Task<Result<Vec<Vec<Movie>>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.duplicates().await }),
        None => Task::ready(Ok(demo::movie::duplicates(cx))),
    }
}

/// Their studios, each with the number of titles that have it.
pub fn studios(items: Vec<ItemRef>, cx: &App) -> Task<Result<Vec<(String, usize)>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.studios(items).await }),
        None => Task::ready(Ok(Vec::new())),
    }
}

/// The sets of all libraries.
pub fn movie_sets(cx: &App) -> Task<Result<Vec<MovieSet>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.movie_sets().await }),
        None => Task::ready(Ok(demo::movie::sets())),
    }
}

/// What the providers list for the sets.
pub fn set_lists(cx: &App) -> Task<Result<HashMap<MovieSetId, Vec<ListedMovie>>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.set_lists().await }),
        None => Task::ready(Ok(demo::movie::set_lists())),
    }
}

/// Stores what differs between the two, and writes the NFO file if the library wants it and `files` allow it. The demo
/// keeps nothing, so its pages do not offer this: see `commands::no_changes`.
pub fn save_movie(before: Movie, after: Movie, files: Files, cx: &App) -> Task<Result<Saved<Movie>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.save_movie(before, after, files).await }),
        None => Task::ready(Err(Error::Internal)),
    }
}

/// Stores what is different in `after`. Creates the set if the id of `before` is [`MovieSetId::NEW`].
pub fn save_movie_set(before: MovieSet, after: MovieSet, files: Files, cx: &App) -> Task<Result<Saved<MovieSet>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.save_movie_set(before, after, files).await }),
        None => Task::ready(Err(Error::Internal)),
    }
}

/// Its movies stay.
pub fn remove_movie_set(id: MovieSetId, files: Files, cx: &App) -> Task<Result<Vec<ItemError>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.remove_movie_set(id, files).await }),
        None => Task::ready(Err(Error::Internal)),
    }
}
