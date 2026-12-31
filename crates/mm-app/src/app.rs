use std::collections::HashSet;
use std::fs::{self, File};
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::thread;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use mm_domain::ids::{JobId, RenameRunId, Timestamp};
use mm_domain::jobs::ItemError;
use mm_files::ThumbnailCache;
use mm_store::Store;
use tempfile::TempDir;
use time::OffsetDateTime;
use tokio::runtime::{Builder, Runtime};
use tokio::task::JoinHandle;

use crate::consent::Consents;
use crate::disk::Disk;
use crate::events::Events;
use crate::jobs::{JobQueue, JobStatus};
use crate::offline::{Offline, forget_id};
use crate::rename::{WrongNames, open_runs};
use crate::scrape::{Matches, Suggestions};
use crate::servers::ServerRefresh;
use crate::services::{Online, Services};
use crate::settings::{KeyFile, Keychain, SecretStore};
use crate::{AppEvent, Error, Restored, Result, backup, lock, tags};

const THUMBNAIL_BYTES: u64 = 1024 * 1024 * 1024;
/// How long closing the app waits for work that does not stop at once. Nothing gets lost after that: the database
/// writes in transactions, renames in a journal.
const SHUTDOWN: Duration = Duration::from_secs(3);

/// The app without its UI. Dropping it cancels all jobs.
pub struct App {
    pub(crate) core: Arc<Core>,
    pub(crate) restored: Option<Restored>,
    /// Where the data of an offline library is, until the app ends.
    pub(crate) temporary: Mutex<Option<TempDir>>,
    /// Only `None` while dropping.
    runtime: Option<Runtime>,
}

/// What use cases and jobs work with.
///
/// A copy shares everything with the original but how it treats files.
#[derive(Clone)]
pub(crate) struct Core {
    pub store: Arc<Store>,
    /// Where the data of the app is.
    pub folder: Arc<Path>,
    pub disk: Disk,
    /// The job that works with this copy.
    pub job: Option<JobId>,
    pub secrets: Arc<dyn SecretStore>,
    pub consents: Arc<Consents>,
    pub thumbnails: Arc<ThumbnailCache>,
    pub jobs: JobQueue,
    pub events: Events,
    pub services: Arc<dyn Services>,
    pub suggestions: Arc<Suggestions>,
    pub matches: Arc<Matches>,
    pub wrong_names: Arc<WrongNames>,
    /// Renames the app did not finish before it was started.
    pub interrupted_renames: Arc<HashSet<RenameRunId>>,
    /// Files changed since the media servers were told.
    pub server_refresh: Arc<ServerRefresh>,
    /// Held while the login at Trakt changes. The code the user is asked to confirm now, if any.
    pub trakt_login: Arc<Mutex<Option<String>>>,
    /// Counts the syncs that were started.
    pub syncs: Arc<Mutex<u64>>,
    /// What was opened, when it can only be read.
    pub offline: Option<Arc<Offline>>,
    /// The offline library could not be brought up to date, and the user knows.
    pub offline_failed: Arc<AtomicBool>,
    /// Somebody looks for the drive of a song whose tags were being written.
    pub waits_for_songs: Arc<AtomicBool>,
    item_changes: Arc<Mutex<()>>,
    /// Keeps other processes away until the last job has ended.
    _lock: Arc<File>,
    /// Calls of the UI that are not done yet.
    calls: Arc<AtomicUsize>,
}

impl Core {
    /// To be held from loading items until they are saved, so that nobody saves an outdated copy.
    pub fn change_items(&self) -> MutexGuard<'_, ()> {
        self.item_changes.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Counts as unfinished work for as long as it lives.
struct Call(Arc<Core>);

impl Call {
    fn new(core: &Arc<Core>) -> Self {
        core.calls.fetch_add(1, Ordering::AcqRel);
        Self(Arc::clone(core))
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        self.0.calls.fetch_sub(1, Ordering::AcqRel);
    }
}

impl App {
    /// Opens the library in `data_folder`, creating both when needed. A backup that waits to
    /// be restored takes its place first. `config_folder` holds API keys and what the user has allowed, away from the data.
    ///
    /// Blocks shortly. The receiver gets all events.
    ///
    /// # Errors
    /// [`Error::DataFolder`], [`Error::InUse`], [`Error::NewerDatabase`] or [`Error::Database`].
    pub fn open(data_folder: &Path, config_folder: &Path) -> Result<(Self, Receiver<AppEvent>)> {
        let secrets = KeyFile::new(config_folder, Keychain);
        Self::open_with_secrets(data_folder, config_folder, Box::new(secrets))
    }

    /// Like [`Self::open`] with another place for API keys, for tests and the demo mode.
    ///
    /// # Errors
    /// The same.
    pub fn open_with_secrets(
        data_folder: &Path,
        config_folder: &Path,
        secrets: Box<dyn SecretStore>,
    ) -> Result<(Self, Receiver<AppEvent>)> {
        let services = Online::new().map_err(|error| {
            tracing::error!(%error, "no secure connections possible");
            Error::Internal
        })?;
        Self::open_with(data_folder, config_folder, secrets, Box::new(services))
    }

    /// Like [`Self::open`], with nothing of the outside world but what is passed in.
    ///
    /// # Errors
    /// The same.
    pub fn open_with(
        data_folder: &Path,
        config_folder: &Path,
        secrets: Box<dyn SecretStore>,
        services: Box<dyn Services>,
    ) -> Result<(Self, Receiver<AppEvent>)> {
        fs::create_dir_all(data_folder).map_err(Error::DataFolder)?;
        let lock = lock::take(data_folder)?;
        let consents = Consents::load(config_folder, data_folder);
        let restored = backup::restore(data_folder, &consents);
        backup::remove_copies(data_folder);
        let database = data_folder.join(backup::DATABASE);
        if !database.exists() {
            forget_id(data_folder).map_err(Error::DataFolder)?;
        }
        let store = Store::open(&database)?;
        let (mut app, events) = Self::build(data_folder, lock, consents, store, secrets, services, None)?;
        app.restored = restored;
        Ok((app, events))
    }

    /// With `offline`, nothing can be changed.
    pub(crate) fn build(
        data_folder: &Path,
        lock: File,
        consents: Consents,
        store: Store,
        secrets: Box<dyn SecretStore>,
        services: Box<dyn Services>,
        offline: Option<Offline>,
    ) -> Result<(Self, Receiver<AppEvent>)> {
        let thumbnails =
            ThumbnailCache::open(&data_folder.join("thumbnails"), THUMBNAIL_BYTES).map_err(Error::DataFolder)?;
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("mm-app")
            .enable_all()
            .build()
            .map_err(Error::DataFolder)?;
        let (sender, receiver) = async_channel::unbounded();
        let events = Events::new(sender);
        let jobs = JobQueue::new(events.clone(), runtime.handle().clone());
        let mut interrupted_renames = HashSet::new();
        if offline.is_some() {
            jobs.close();
        } else {
            interrupted_renames = open_runs(&store)?;
        }
        let core = Core {
            store: Arc::new(store),
            folder: data_folder.into(),
            disk: if offline.is_some() { Disk::Keep } else { Disk::Write },
            job: None,
            secrets: secrets.into(),
            consents: Arc::new(consents),
            thumbnails: Arc::new(thumbnails),
            jobs,
            events,
            services: services.into(),
            suggestions: Arc::default(),
            matches: Arc::default(),
            wrong_names: Arc::default(),
            interrupted_renames: Arc::new(interrupted_renames),
            server_refresh: Arc::default(),
            trakt_login: Arc::default(),
            syncs: Arc::default(),
            offline: offline.map(Arc::new),
            offline_failed: Arc::default(),
            waits_for_songs: Arc::default(),
            item_changes: Arc::default(),
            _lock: Arc::new(lock),
            calls: Arc::default(),
        };
        let core = Arc::new(core);
        if core.offline.is_none() {
            tags::start_at_open(&core);
        }
        let temporary = Mutex::default();
        Ok((Self { core, restored: None, temporary, runtime: Some(runtime) }, receiver))
    }

    /// Runs blocking work on a thread of the app.
    pub(crate) fn run<T: Send + 'static>(&self, work: impl FnOnce(&Core) -> Result<T> + Send + 'static) -> Reply<T> {
        let call = Call::new(&self.core);
        Reply(
            self.runtime().spawn_blocking(move || {
                catch_unwind(AssertUnwindSafe(|| work(&call.0))).unwrap_or(Err(Error::Internal))
            }),
        )
    }

    /// Several calls in one. They go on without the UI, and [`Self::finish`] waits for all of them.
    pub fn together<T: Send + 'static>(&self, work: impl Future<Output = Result<T>> + Send + 'static) -> Reply<T> {
        let call = Call::new(&self.core);
        Reply(self.runtime().spawn(async move {
            let result = work.await;
            drop(call);
            result
        }))
    }

    fn runtime(&self) -> &Runtime {
        self.runtime.as_ref().expect("the runtime lives as long as the app")
    }

    /// Before the app ends: takes no more jobs, and waits until the running ones are done with their item and all calls
    /// have ended. `false` when that takes longer than `limit`.
    ///
    /// **Blocks**.
    #[must_use]
    pub fn finish(&self, limit: Duration) -> bool {
        let start = Instant::now();
        self.core.events.watch().stop();
        self.core.jobs.close();
        // The app may end without dropping anything.
        let _temporary = self.temporary.lock().unwrap_or_else(PoisonError::into_inner).take();
        while self.core.jobs.is_running() || self.core.calls.load(Ordering::Acquire) > 0 {
            if start.elapsed() >= limit {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
        true
    }

    /// From now on Ctrl-C, a request to end and a closed terminal do not end the process, but its jobs, with the programs
    /// they run. For work without a window: whoever calls this ends when [`Self::is_stopped`].
    ///
    /// # Errors
    /// The system does not tell about signals.
    pub fn stop_on_signals(&self) -> std::io::Result<()> {
        let core = Arc::clone(&self.core);
        let _runtime = self.runtime().enter();
        #[cfg(unix)]
        let signal = {
            use tokio::signal::unix::{SignalKind, signal};
            let mut interrupt = signal(SignalKind::interrupt())?;
            let (mut terminate, mut hang_up) = (signal(SignalKind::terminate())?, signal(SignalKind::hangup())?);
            async move {
                tokio::select! {
                    _ = interrupt.recv() => {}
                    _ = terminate.recv() => {}
                    _ = hang_up.recv() => {}
                }
            }
        };
        #[cfg(not(unix))]
        let signal = async { drop(tokio::signal::ctrl_c().await) };
        self.runtime().spawn(async move {
            signal.await;
            core.jobs.close();
        });
        Ok(())
    }

    /// No job starts any more.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.core.jobs.is_closed()
    }

    /// Jobs that wait, run or ended lately, oldest first.
    #[must_use]
    pub fn jobs(&self) -> Vec<JobStatus> {
        self.core.jobs.statuses()
    }

    /// What went wrong in a job so far. For a failed job the last entry is the reason.
    #[must_use]
    pub fn job_errors(&self, job: JobId) -> Vec<ItemError> {
        self.core.jobs.errors(job)
    }

    /// Stops a job after the item in work. What it has done stays.
    pub fn cancel_job(&self, job: JobId) {
        self.core.jobs.cancel(job);
    }

    /// Takes a job that has ended off the list, with its errors.
    pub fn dismiss_job(&self, job: JobId) {
        self.core.jobs.dismiss(job);
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.core.events.watch().stop();
        self.core.jobs.close();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(SHUTDOWN);
        }
    }
}

/// The result of a call, to be awaited on any executor. The work goes on when this is dropped.
#[must_use = "it tells whether the call worked"]
pub struct Reply<T>(JoinHandle<Result<T>>);

impl<T> Future for Reply<T> {
    type Output = Result<T>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0).poll(context).map(|result| result.unwrap_or(Err(Error::Internal)))
    }
}

pub(crate) fn now() -> Timestamp {
    Timestamp(OffsetDateTime::now_utc().unix_timestamp())
}
