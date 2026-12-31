//! The connection to `mm-app`: opens it, brings its data into the globals the views read, and saves what the user
//! changes. Demo mode runs without it.
//!
//! Work in the background starts in `app/commands.rs`; [`details`] loads and saves single items.

mod artwork;
mod backup;
mod cleanup;
mod details;
mod errors;
mod export;
mod folder;
mod loading;
mod matching;
mod offline;
pub mod online;
mod quitting;
pub mod rename;
mod saving;
mod tags;
mod tv;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use gpui_kit::{App, Global, Subscription, Task};
use mm_app::{AppEvent, ThumbnailWidth};
use mm_domain::ids::{JobId, LibraryId};
use mm_domain::settings::Settings;

use super::library_data::{ImageBytes, LibraryData, LoadImage};
use super::library_look::Looks;
use super::log;
pub use artwork::{Owner, artwork_candidates, artwork_owner, remove_artwork, set_artwork};
pub use backup::{accept_backup, back_up, read_backup, tell_restored, weekly_backups};
pub use cleanup::{find_leftovers, remaining_leftovers};
pub use details::{
    album, artist, duplicates, folder_space, movie, movie_sets, remove_movie_set, save_album, save_artist, save_movie,
    save_movie_set, set_lists, stored_files, studios, video_problems,
};
pub use errors::{code_text, error_text};
pub use export::export;
pub use folder::{Refused, config_folder, confirm_folder, data_folder};
use loading::Libraries;
pub use loading::{has_ended, has_news, reload_libraries, show_jobs};
pub use matching::{
    Asking, Decision, FileFacts, Stored, decide, file_facts, preview_match, preview_undo, search, suggestions,
};
pub use offline::{accept_offline_folder, open_offline, start_offline, stop_updates};
use online::Source;
pub use quitting::{quit, restart, start_again};
pub use tags::{preview_tags, remove_tag_backups, tag_backup_size, tag_runs};
pub use tv::{
    assign_episode, episode, episode_orders, episodes, renumber_episodes, save_episode, save_season, save_show,
    set_episode_order, show, show_of, show_of_season,
};

/// After a restart, the app from before may not have ended yet.
const PATIENCE: Duration = Duration::from_secs(3);
const LARGEST_OWN_IMAGE: u64 = 64 * 1024 * 1024;

pub struct Backend {
    app: Arc<mm_app::App>,
    folder: PathBuf,
    /// Libraries whose titles are being loaded, and whether they changed meanwhile.
    loading: HashMap<LibraryId, bool>,
    /// Failed jobs the user was told about.
    announced: HashSet<JobId>,
    saving_settings: Option<Task<()>>,
    saving_looks: Option<Task<()>>,
    is_quitting: bool,
    /// The app starts again when it has ended.
    is_restarting: bool,
    _subscriptions: [Subscription; 2],
}

impl Global for Backend {}

/// The app without its window, ready to be shown.
pub struct Opened {
    app: Arc<mm_app::App>,
    events: Receiver<AppEvent>,
    folder: PathBuf,
    pub settings: Settings,
    pub looks: Looks,
    libraries: Libraries,
}

/// Opens the library in `folder`. Reads and writes files, so run it on a worker.
pub async fn open(folder: PathBuf) -> mm_app::Result<Opened> {
    let start = Instant::now();
    loop {
        match mm_app::App::open(&folder, &folder::config_folder(&folder)) {
            Err(mm_app::Error::InUse) if start.elapsed() < PATIENCE => {}
            app => return prepare(app?, folder).await,
        }
    }
}

/// [`open`] with invented providers and keys.
#[cfg(test)]
pub async fn open_with(
    folder: PathBuf,
    secrets: Box<dyn mm_app::SecretStore>,
    services: Box<dyn mm_app::Services>,
) -> mm_app::Result<Opened> {
    let app = mm_app::App::open_with(&folder, &folder::config_folder(&folder), secrets, services)?;
    prepare(app, folder).await
}

async fn prepare((app, events): (mm_app::App, Receiver<AppEvent>), folder: PathBuf) -> mm_app::Result<Opened> {
    let settings = app.settings().await?;
    let libraries = loading::libraries(&app).await?;
    let looks = saving::read_looks(&folder);
    Ok(Opened { app: Arc::new(app), events, folder, settings, looks, libraries })
}

/// Makes the data of `opened` available and keeps it up to date. The settings and looks must be globals already.
pub fn connect(opened: Opened, cx: &mut App) {
    let Opened { app, events, folder, libraries, .. } = opened;
    let subscriptions = saving::observe(cx);
    cx.set_global(LibraryData::new(image_loader(&app)));
    cx.set_global(Backend {
        app,
        folder,
        loading: HashMap::new(),
        announced: HashSet::new(),
        saving_settings: None,
        saving_looks: None,
        is_quitting: false,
        is_restarting: false,
        _subscriptions: subscriptions,
    });
    loading::show_libraries(libraries, cx);
    loading::follow(events, cx);
    quitting::observe(cx);
    crate::ui::rename::check_interrupted(cx);
}

impl Backend {
    /// `None` in demo mode.
    pub fn app(cx: &App) -> Option<Arc<mm_app::App>> {
        cx.try_global::<Self>().map(|backend| Arc::clone(&backend.app))
    }

    /// Where the log is; `None` in demo mode.
    pub fn log_file(cx: &App) -> Option<PathBuf> {
        cx.try_global::<Self>().map(|backend| backend.folder.join(log::FILE_NAME))
    }
}

fn image_loader(app: &Arc<mm_app::App>) -> LoadImage {
    let app = Arc::clone(app);
    Arc::new(move |image, width| {
        let width = match width {
            0..=160 => ThumbnailWidth::W160,
            161..=320 => ThumbnailWidth::W320,
            321..=640 => ThumbnailWidth::W640,
            _ => ThumbnailWidth::W1280,
        };
        match online::source_of(image) {
            Some(Source::Url(url)) => return read(&app.preview_image(&url, width)?).map(ImageBytes::Encoded),
            Some(Source::File(path)) => return read_own(&path).map(ImageBytes::Encoded),
            None => {}
        }
        let file = app.thumbnail(image, width).inspect_err(|error| tracing::warn!(%error, "no thumbnail")).ok()??;
        read(&file).map(ImageBytes::Encoded)
    })
}

/// A file the user chose. The preview needs no huge ones.
fn read_own(file: &Path) -> Option<Vec<u8>> {
    let size = std::fs::metadata(file).ok()?.len();
    (size <= LARGEST_OWN_IMAGE).then(|| read(file)).flatten()
}

fn read(file: &Path) -> Option<Vec<u8>> {
    std::fs::read(file).inspect_err(|error| tracing::debug!(%error, "thumbnail not readable")).ok()
}
