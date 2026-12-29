//! From `mm-app` into [`LibraryData`]: libraries, titles and jobs. Only changed libraries load again, on worker threads.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use gpui_kit::{App, AppContext as _, AsyncApp, BorrowAppContext as _};
use mm_app::{AppEvent, JobStatus};
use mm_domain::ids::{LibraryId, RootId, Timestamp};
use mm_domain::jobs::{JobKind, JobState};
use mm_domain::library::{Library, LibraryKind};
use time::OffsetDateTime;

use super::{Backend, code_text};
use crate::app::i18n::{t, tr};
use crate::app::library_data::{LibraryData, Shelf, Trouble};
use crate::app::library_look::Looks;
use crate::app::logbook::Logbook;
use crate::app::title::{Title, TitleRow};
use crate::ui::jobs::job_text;
use crate::ui::widgets::{problem_anywhere, toast_anywhere};

/// Between two looks at the events. Jobs report more often than anybody can read.
const EVENT_PAUSE: Duration = Duration::from_millis(200);
/// Between two loads of the same library while a job changes it.
const LOAD_PAUSE: Duration = Duration::from_secs(1);

/// All libraries, and the folders that the last scan could not reach.
pub struct Libraries {
    libraries: Vec<Library>,
    offline: HashSet<RootId>,
}

pub async fn libraries(app: &mm_app::App) -> mm_app::Result<Libraries> {
    Ok(Libraries { libraries: app.libraries().await?, offline: app.offline_roots().await? })
}

/// Reads the libraries again; new ones are there when this ends, their titles follow.
pub async fn reload_libraries(app: &mm_app::App, cx: &mut AsyncApp) {
    match libraries(app).await {
        Ok(libraries) => cx.update(|cx| show_libraries(libraries, cx)),
        Err(error) => tracing::error!(%error, "libraries not loaded"),
    }
}

pub fn show_libraries(Libraries { libraries, offline }: Libraries, cx: &mut App) {
    let ids: Vec<LibraryId> = libraries.iter().map(|library| library.id).collect();
    LibraryData::update(cx, |data| {
        for library in &libraries {
            let gone = library.roots.iter().filter(|root| offline.contains(&root.id)).collect::<Vec<_>>();
            let trouble = gone.first().map(|root| Trouble::DriveMissing {
                folder: root.path.clone(),
                is_whole_library: gone.len() == library.roots.len(),
            });
            data.set_trouble(library.id, trouble);
        }
        data.set_libraries(libraries);
    });
    for id in ids {
        if LibraryData::global(cx).shelf(id).is_none() {
            reload(id, cx);
        }
    }
}

/// Watches the events for as long as the app runs.
pub fn follow(events: Receiver<AppEvent>, cx: &App) {
    cx.spawn(async move |cx| {
        while let Ok(first) = events.recv().await {
            let (mut items, mut jobs, mut libraries) = (HashSet::new(), HashMap::new(), false);
            for event in std::iter::once(first).chain(std::iter::from_fn(|| events.try_recv().ok())) {
                match event {
                    AppEvent::ItemsChanged(library) => {
                        items.insert(library);
                    }
                    AppEvent::Job(status) => {
                        jobs.insert(status.progress.id, status);
                    }
                    AppEvent::LibrariesChanged => libraries = true,
                    // The log takes them below.
                    AppEvent::FilesChanged => {}
                }
            }
            if libraries && let Some(app) = cx.update(|cx| Backend::app(cx)) {
                reload_libraries(&app, cx).await;
            }
            cx.update(|cx| {
                Logbook::collect(cx);
                if !jobs.is_empty() {
                    show_jobs(cx);
                    announce(jobs.into_values(), cx);
                }
                for library in items {
                    reload(library, cx);
                }
            });
            cx.background_executor().timer(EVENT_PAUSE).await;
        }
    })
    .detach();
}

pub fn show_jobs(cx: &mut App) {
    let Some(app) = Backend::app(cx) else { return };
    // Unfinished ones in the order they run, then the others, latest first.
    let (mut jobs, mut ended): (Vec<_>, Vec<_>) = app.jobs().into_iter().partition(|job| !has_ended(job));
    ended.reverse();
    jobs.append(&mut ended);
    LibraryData::update(cx, |data| data.set_jobs(jobs));
}

/// Notes when scans ended, and tells the user about jobs that ended with problems and folders without news, once each.
fn announce(jobs: impl Iterator<Item = JobStatus>, cx: &mut App) {
    for job in jobs.filter(has_ended) {
        let is_whole = job.folders.is_empty();
        if let (JobKind::Scan, JobState::Done, Some(library)) = (job.progress.kind, job.progress.state, job.library)
            && is_whole
        {
            Looks::note_scan(library, Timestamp(OffsetDateTime::now_utc().unix_timestamp()), cx);
        }
        let id = job.progress.id;
        let is_failed = job.progress.state == JobState::Failed;
        let count = job.progress.error_count;
        let Some(app) = Backend::app(cx) else { return };
        let found_nothing = job.wants_answer && !job.has_news && job.progress.state == JobState::Done && count == 0;
        let is_worth_it = is_failed || count > 0 || found_nothing;
        if job.is_quiet || !is_worth_it || !cx.global_mut::<Backend>().announced.insert(id) {
            continue;
        }
        if found_nothing {
            toast_anywhere(t("job.no_news"), cx);
            continue;
        }
        let name = job_text(&job, cx);
        let text = if is_failed {
            let cause = app.job_errors(id).last().map_or(t("error.internal"), |error| code_text(error.code));
            tr("job.failed_because", &[("job", &name), ("cause", &cause)])
        } else {
            tr("job.ended_with_problems", &[("job", &name), ("n", &count)])
        };
        problem_anywhere(text, cx);
    }
}

pub fn has_ended(job: &JobStatus) -> bool {
    !matches!(job.progress.state, JobState::Queued | JobState::Running)
}

/// Whether the titles on screen are older than what a job has stored.
pub fn has_news(id: LibraryId, cx: &App) -> bool {
    cx.try_global::<Backend>().is_some_and(|backend| backend.loading.get(&id) == Some(&true))
}

/// Loads the titles of a library, once at a time and not all the time.
fn reload(id: LibraryId, cx: &mut App) {
    let loading = &mut cx.global_mut::<Backend>().loading;
    if let Some(changed) = loading.get_mut(&id) {
        *changed = true;
        return;
    }
    loading.insert(id, false);
    cx.spawn(async move |cx| {
        loop {
            let Some((app, kind)) = cx.update(|cx| {
                let kind = LibraryData::global(cx).library(id).map(|library| library.kind);
                Backend::app(cx).zip(kind)
            }) else {
                // Removed meanwhile.
                break;
            };
            let (shelf, artists) = cx
                .background_spawn(async move {
                    match kind {
                        LibraryKind::Music => music(&app, id).await.map(|(albums, artists)| (albums, Some(artists))),
                        _ => shelf(&app, id, kind).await.map(|shelf| (shelf, None)),
                    }
                })
                .await
                .map_or_else(|error| (Err(error), None), |(shelf, artists)| (Ok(shelf), artists));
            cx.update(|cx| show_shelf(id, shelf, artists, cx));
            cx.background_executor().timer(LOAD_PAUSE).await;
            let changed = cx.update(|cx| cx.global_mut::<Backend>().loading.get_mut(&id).is_some_and(std::mem::take));
            if !changed {
                break;
            }
        }
        cx.update(|cx| cx.global_mut::<Backend>().loading.remove(&id));
    })
    .detach();
}

fn show_shelf(id: LibraryId, shelf: mm_app::Result<Shelf>, artists: Option<Shelf>, cx: &mut App) {
    cx.update_global::<LibraryData, _>(|data, _| match shelf {
        Ok(_) if data.library(id).is_none() => {}
        Ok(shelf) => {
            if data.trouble(id) == Some(&Trouble::NotLoaded) {
                data.set_trouble(id, None);
            }
            data.set_shelf(id, shelf);
            if let Some(artists) = artists {
                data.set_artists(id, artists);
            }
        }
        Err(error) => {
            tracing::error!(%error, ?id, "titles not loaded");
            // What is on screen is better than nothing.
            if data.shelf(id).is_none() {
                data.set_trouble(id, Some(Trouble::NotLoaded));
            }
        }
    });
}

async fn shelf(app: &Arc<mm_app::App>, id: LibraryId, kind: LibraryKind) -> mm_app::Result<Shelf> {
    let start = Instant::now();
    let mut all: Vec<Title> = Vec::new();
    if kind.has_movies() {
        // Both run at the same time.
        let (rows, texts) = (app.movies(Some(id)), app.movie_search_texts());
        all.extend(titles(rows.await?, texts.await?, |row| row.id, TitleRow::Movie));
    }
    if kind.has_shows() {
        let (rows, texts) = (app.shows(Some(id)), app.show_search_texts());
        all.extend(titles(rows.await?, texts.await?, |row| row.id, TitleRow::Show));
    }
    let shelf = Shelf::new(all).with_unassigned(app.unassigned_videos(id).await?);
    tracing::debug!(?id, titles = shelf.titles.len(), elapsed = ?start.elapsed(), "titles loaded");
    Ok(shelf)
}

/// The albums and the artists. An album that is gone is not listed at all; it comes back with its files.
async fn music(app: &mm_app::App, id: LibraryId) -> mm_app::Result<(Shelf, Shelf)> {
    let (albums, artists) = (app.albums(Some(id)), app.artists(Some(id)));
    let (albums, artists) = (albums.await?, artists.await?);
    let sort_names: HashMap<_, _> =
        artists.iter().filter_map(|artist| Some((artist.id, artist.sort_name.clone()?))).collect();
    let albums = albums.into_iter().filter(|album| !album.gone).map(|album| {
        let sort_name = sort_names.get(&album.artist_id);
        Title::from_row(TitleRow::Album(album), None).by_artist(sort_name.map(String::as_str))
    });
    let artists = artists.into_iter().map(|artist| Title::from_row(TitleRow::Artist(artist), None));
    let albums = Shelf::new(albums.collect()).with_unassigned(app.unassigned_videos(id).await?);
    Ok((albums, Shelf::new(artists.collect())))
}

fn titles<Row, Id: Eq + Hash>(
    rows: Vec<Row>,
    texts: Vec<(Id, String)>,
    id_of: impl Fn(&Row) -> Id,
    wrap: impl Fn(Row) -> TitleRow,
) -> Vec<Title> {
    let mut texts: HashMap<Id, String> = texts.into_iter().collect();
    rows.into_iter()
        .map(|row| {
            let text = texts.remove(&id_of(&row));
            Title::from_row(wrap(row), text.as_deref())
        })
        .collect()
}
