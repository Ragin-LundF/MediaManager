//! Everything about one item, loaded when its page asks. In demo mode it is invented.

use std::collections::HashMap;

use gpui_kit::{App, AppContext as _, Task};
use mm_app::{Duplicates, Error, Files, FolderSpace, Result, Saved, StoredFiles};
use mm_domain::files::FileProblem;
use mm_domain::ids::{AlbumId, ArtistId, ItemRef, MediaFileId, MovieId, MovieSetId};
use mm_domain::jobs::ItemError;
use mm_domain::library::LibraryRoot;
use mm_domain::movies::{ListedMovie, Movie, MovieSet};
use mm_domain::music::{Album, Artist, Track};

use super::Backend;
use crate::app::demo;

type AlbumTracks = (Album, Vec<Track>);

/// `None` when it was removed.
pub fn movie(id: MovieId, cx: &App) -> Task<Result<Option<Movie>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.movie(id).await }),
        None => Task::ready(Ok(demo::movie::movie(id, cx))),
    }
}

/// The videos of a movie, or of the show that a show, season or episode belongs to, that may be damaged.
pub fn video_problems(item: ItemRef, cx: &App) -> Task<HashMap<MediaFileId, FileProblem>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(demo::video_problems(item, cx)) };
    cx.background_spawn(async move {
        let problems = app.video_problems(item).await;
        problems.inspect_err(|error| tracing::warn!(%error, "problems not loaded")).unwrap_or_default()
    })
}

/// `None` when it was removed. With its tracks by disc and number.
pub fn album(id: AlbumId, cx: &App) -> Task<Result<Option<AlbumTracks>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.album(id).await }),
        None => Task::ready(Ok(demo::music::album(id, cx))),
    }
}

/// `None` when it was removed.
pub fn artist(id: ArtistId, cx: &App) -> Task<Result<Option<Artist>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.artist(id).await }),
        None => Task::ready(Ok(demo::music::artist(id, cx))),
    }
}

/// What is there more than once in all libraries.
pub fn duplicates(cx: &App) -> Task<Result<Duplicates>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.duplicates().await }),
        None => Task::ready(Ok(demo::movie::duplicates(cx))),
    }
}

/// What the videos and tracks of each library take.
pub fn stored_files(cx: &App) -> Task<Result<Vec<StoredFiles>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.stored_files().await }),
        None => Task::ready(demo::storage::stored_files(cx)),
    }
}

/// How full the drive of a library folder is. A drive that hangs answers late or never.
pub fn folder_space(root: LibraryRoot, cx: &App) -> Task<FolderSpace> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.folder_space(root).await }),
        None => demo::storage::folder_space(&root, cx),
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

pub fn save_album(before: Album, after: Album, files: Files, cx: &App) -> Task<Result<Saved<Album>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.save_album(before, after, files).await }),
        None => Task::ready(Err(Error::Internal)),
    }
}

pub fn save_artist(before: Artist, after: Artist, files: Files, cx: &App) -> Task<Result<Saved<Artist>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.save_artist(before, after, files).await }),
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
