//! Finding out which title a file is. Demo mode answers with invented titles and stores nothing.

use std::path::PathBuf;

use gpui_kit::{App, AppContext as _, Task};
use mm_app::{Error, Result, ScrapeOptions, SearchQuery};
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, LibraryId, ShowId};
use mm_domain::jobs::ItemError;
use mm_domain::metadata::ExternalId;
use mm_domain::movies::Movie;
use mm_domain::scraped::SearchResult;

use super::{Backend, movie};
use crate::app::demo;
use crate::app::library_data::LibraryData;

/// The likeliest titles, best first.
pub fn suggestions(item: ItemRef, cx: &App) -> Task<Result<Vec<SearchResult>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.suggestions(item).await }),
        None => Task::ready(demo::scrape::suggestions(item, cx)),
    }
}

/// The title can also be a link or an id.
pub fn search(library: LibraryId, query: SearchQuery, cx: &App) -> Task<Result<Vec<SearchResult>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.search(library, query).await }),
        None => Task::ready(demo::scrape::search(&query, cx)),
    }
}

/// Makes `item` this title. Gives the files that could not be written. The work goes on when the task is dropped.
pub fn apply_match(item: ItemRef, id: ExternalId, options: ScrapeOptions, cx: &App) -> Task<Result<Vec<ItemError>>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Ok(Vec::new())) };
    let applied = app.apply_match(item, id, options);
    cx.background_spawn(applied)
}

/// Takes back the last [`apply_match`]. Gives the files that could not be written.
pub fn undo_match(item: ItemRef, cx: &App) -> Task<Result<Vec<ItemError>>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Ok(Vec::new())) };
    let undone = app.undo_match(item);
    cx.background_spawn(undone)
}

/// A hidden title is no movie or series: nobody asks for its name again.
pub fn set_hidden(item: ItemRef, hidden: bool, cx: &App) -> Task<Result<Vec<ItemError>>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Ok(Vec::new())) };
    let done = app.set_hidden(vec![item], hidden);
    cx.background_spawn(async move { done.await.map(|()| Vec::new()) })
}

/// What helps to recognise a title: where it is, and a video to look at.
#[derive(Debug, Clone, Default)]
pub struct FileFacts {
    pub folder: Option<PathBuf>,
    pub video: Option<MediaFile>,
}

pub fn file_facts(item: ItemRef, cx: &App) -> Task<Result<FileFacts>> {
    match (item, Backend::app(cx)) {
        (ItemRef::Movie(id), _) => {
            let movie = movie(id, cx);
            cx.spawn(async move |cx| Ok(movie.await?.map_or_default(|movie| cx.update(|cx| of_movie(&movie, cx)))))
        }
        (ItemRef::Show(id), Some(app)) => cx.spawn(async move |cx| {
            let show = app.show(id).await?.ok_or(Error::NotFound)?.show;
            let folder = cx.update(|cx| Some(root(show.library_id, show.root_id, cx)?.join(&show.folder)));
            Ok(FileFacts { folder, video: first_episode(&app, id).await? })
        }),
        _ => Task::ready(Ok(FileFacts::default())),
    }
}

fn of_movie(movie: &Movie, cx: &App) -> FileFacts {
    let video = movie.files.iter().find(|file| file.role == FileRole::Video).cloned();
    let folder = root(movie.library_id, movie.root_id, cx).map(|root| root.join(&movie.folder));
    FileFacts { folder, video }
}

fn root(library: LibraryId, root: mm_domain::ids::RootId, cx: &App) -> Option<PathBuf> {
    let library = LibraryData::global(cx).library(library)?;
    library.roots.iter().find(|known| known.id == root).map(|root| root.path.clone())
}

async fn first_episode(app: &mm_app::App, show: ShowId) -> Result<Option<MediaFile>> {
    let episodes = app.episodes(show).await?;
    let Some(first) = episodes.iter().find(|episode| episode.has_video()) else { return Ok(None) };
    let files = app.episode(first.id).await?.map_or_default(|episode| episode.files);
    Ok(files.into_iter().find(|file| file.role == FileRole::Video))
}
