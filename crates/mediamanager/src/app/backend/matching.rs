//! Finding out which title a file is. Demo mode answers with invented titles and stores nothing.

use std::path::PathBuf;
use std::sync::Arc;

use async_channel::Receiver;
use gpui_kit::{App, AppContext as _, Task};
use mm_app::{Error, Files, Result, ScrapeOptions, SearchListener, SearchQuery, SearchStep};
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, LibraryId, ShowId};
use mm_domain::jobs::ItemError;
use mm_domain::metadata::ExternalId;
use mm_domain::movies::Movie;
use mm_domain::scraped::SearchResult;

use super::{Backend, movie};
use crate::app::demo;
use crate::app::library_data::LibraryData;

/// An answer on its way, and what is done for it meanwhile.
pub struct Asking {
    pub answer: Task<Result<Vec<SearchResult>>>,
    pub steps: Receiver<SearchStep>,
}

/// The likeliest titles, best first.
pub fn suggestions(item: ItemRef, cx: &App) -> Asking {
    let (listener, steps) = listener();
    let answer = match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.suggestions_with(item, listener).await }),
        None => demo::scrape::asked(demo::scrape::suggestions(item, cx), &listener, cx),
    };
    Asking { answer, steps }
}

/// The title can also be a link or an id.
pub fn search(item: ItemRef, query: SearchQuery, cx: &App) -> Asking {
    let (listener, steps) = listener();
    let answer = match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.search_with(item, query, listener).await }),
        None => demo::scrape::asked(demo::scrape::search(item, &query, cx), &listener, cx),
    };
    Asking { answer, steps }
}

fn listener() -> (SearchListener, Receiver<SearchStep>) {
    let (sender, steps) = async_channel::unbounded();
    // Without the page nobody wants to know.
    (Arc::new(move |step| _ = sender.try_send(step)), steps)
}

/// What the user decided about a title.
#[derive(Debug, Clone)]
pub enum Decision {
    /// It is this one.
    Match(ExternalId, ScrapeOptions),
    /// It is no movie or series: nobody asks for its name again.
    Hide,
    /// Nothing, or not any more.
    Open,
}

/// A decision that was stored, or is just being stored.
#[derive(Debug, Clone)]
pub struct Stored {
    decision: Decision,
    /// Tells once whether it worked.
    worked: Receiver<bool>,
}

impl Stored {
    /// Whether taking it back can change files.
    pub fn is_match(&self) -> bool {
        matches!(self.decision, Decision::Match(..))
    }

    /// `false` once a newer decision waits for this one or took it back.
    pub fn is_last(&self) -> bool {
        self.worked.receiver_count() == 1 && !self.worked.is_empty()
    }
}

/// Shows in `files` what a match would do. The demo invents it.
pub fn preview_match(
    item: ItemRef,
    id: ExternalId,
    options: ScrapeOptions,
    files: Files,
    cx: &App,
) -> Task<Result<()>> {
    let Some(app) = Backend::app(cx) else {
        if let Files::Preview(preview) = files {
            demo::confirm::one(item, &preview, cx);
        }
        return Task::ready(Ok(()));
    };
    cx.background_spawn(async move { app.apply_match(item, id, options, files).await.map(|_| ()) })
}

/// Shows in `files` what it takes to undo a match.
pub fn preview_undo(item: ItemRef, files: Files, cx: &App) -> Task<Result<()>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Ok(())) };
    cx.background_spawn(async move { app.undo_match(item, files).await.map(|_| ()) })
}

/// Waits for `before`, takes it back, and stores `decision`, both as `files` say. The steps never overtake each other
/// and go on when the task is dropped or the app is about to quit. Gives the files that could not be written.
pub fn decide(
    item: ItemRef,
    before: Option<Stored>,
    decision: Decision,
    files: Files,
    cx: &App,
) -> (Stored, Task<Result<Vec<ItemError>>>) {
    let (sender, worked) = async_channel::bounded(1);
    let stored = Stored { decision: decision.clone(), worked };
    let Some(app) = Backend::app(cx) else {
        let _ = sender.try_send(true);
        return (stored, Task::ready(Ok(Vec::new())));
    };
    let calls = Arc::clone(&app);
    let name = LibraryData::global(cx).find(item).map(|(_, title)| title.name().to_owned());
    let done = app.together(async move {
        let result = replace(&calls, item, before, decision, files).await;
        if let Err(error) = &result {
            // While the app quits nobody is left to show it.
            tracing::warn!(%error, title = name, "a decision about a title was not saved");
        }
        let _ = sender.try_send(result.is_ok());
        result
    });
    (stored, cx.background_spawn(done))
}

async fn replace(
    app: &mm_app::App,
    item: ItemRef,
    before: Option<Stored>,
    decision: Decision,
    files: Files,
) -> Result<Vec<ItemError>> {
    let mut undone = Vec::new();
    if let Some(Stored { decision, worked }) = before
        && worked.recv().await == Ok(true)
    {
        match decision {
            Decision::Match(..) => undone = app.undo_match(item, files.clone()).await?,
            Decision::Hide => app.set_hidden(vec![item], false).await?,
            Decision::Open => {}
        }
    }
    let mut problems = match decision {
        Decision::Match(id, options) => app.apply_match(item, id, options, files).await?,
        Decision::Hide => app.set_hidden(vec![item], true).await.map(|()| Vec::new())?,
        Decision::Open => Vec::new(),
    };
    problems.append(&mut undone);
    Ok(problems)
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
        (ItemRef::Album(id), _) => {
            let album = super::album(id, cx);
            cx.spawn(async move |cx| {
                let Some((album, _)) = album.await? else { return Ok(FileFacts::default()) };
                let folder = cx.update(|cx| Some(root(album.library_id, album.root_id, cx)?.join(&album.folder)));
                Ok(FileFacts { folder, video: None })
            })
        }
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
