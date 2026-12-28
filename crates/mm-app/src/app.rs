use std::collections::HashSet;
use std::fs;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::thread;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use mm_domain::ids::{JobId, RenameRunId, Timestamp};
use mm_domain::jobs::ItemError;
use mm_files::ThumbnailCache;
use mm_store::Store;
use time::OffsetDateTime;
use tokio::runtime::{Builder, Runtime};
use tokio::task::JoinHandle;

use crate::events::Events;
use crate::jobs::{JobQueue, JobStatus};
use crate::rename::{WrongNames, open_runs};
use crate::scrape::{Matches, Suggestions};
use crate::services::{Online, Services};
use crate::settings::{Keychain, SecretStore};
use crate::{AppEvent, Error, Result};

const THUMBNAIL_BYTES: u64 = 1024 * 1024 * 1024;
/// How long closing the app waits for work that does not stop at once. Nothing gets lost after that: the database
/// writes in transactions, renames in a journal.
const SHUTDOWN: Duration = Duration::from_secs(3);

/// The app without its UI. Dropping it cancels all jobs.
pub struct App {
    pub(crate) core: Arc<Core>,
    /// Only `None` while dropping.
    runtime: Option<Runtime>,
}

/// What use cases and jobs work with.
pub(crate) struct Core {
    pub store: Store,
    pub secrets: Box<dyn SecretStore>,
    pub thumbnails: ThumbnailCache,
    pub jobs: JobQueue,
    pub events: Events,
    pub services: Box<dyn Services>,
    pub suggestions: Suggestions,
    pub matches: Matches,
    pub wrong_names: WrongNames,
    /// Renames the app did not finish before it was started.
    pub interrupted_renames: HashSet<RenameRunId>,
    item_changes: Mutex<()>,
    /// Calls of the UI that are not done yet.
    calls: AtomicUsize,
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
    /// Opens the library in `data_folder`, creating both when needed. API keys live in the keychain of the system.
    ///
    /// Blocks shortly. The receiver gets all events.
    ///
    /// # Errors
    /// [`Error::DataFolder`], [`Error::NewerDatabase`] or [`Error::Database`].
    pub fn open(data_folder: &Path) -> Result<(Self, Receiver<AppEvent>)> {
        Self::open_with_secrets(data_folder, Box::new(Keychain))
    }

    /// Like [`Self::open`] with another place for API keys, for tests and the demo mode.
    ///
    /// # Errors
    /// The same.
    pub fn open_with_secrets(data_folder: &Path, secrets: Box<dyn SecretStore>) -> Result<(Self, Receiver<AppEvent>)> {
        let services = Online::new().map_err(|error| {
            tracing::error!(%error, "no secure connections possible");
            Error::Internal
        })?;
        Self::open_with(data_folder, secrets, Box::new(services))
    }

    /// Like [`Self::open`], with nothing of the outside world but what is passed in.
    ///
    /// # Errors
    /// The same.
    pub fn open_with(
        data_folder: &Path,
        secrets: Box<dyn SecretStore>,
        services: Box<dyn Services>,
    ) -> Result<(Self, Receiver<AppEvent>)> {
        fs::create_dir_all(data_folder).map_err(Error::DataFolder)?;
        let store = Store::open(&data_folder.join("library.db"))?;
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
        let interrupted_renames = open_runs(&store)?;
        let jobs = JobQueue::new(events.clone(), runtime.handle().clone());
        let core = Core {
            store,
            secrets,
            thumbnails,
            jobs,
            events,
            services,
            suggestions: Suggestions::default(),
            matches: Matches::default(),
            wrong_names: WrongNames::default(),
            interrupted_renames,
            item_changes: Mutex::new(()),
            calls: AtomicUsize::new(0),
        };
        Ok((Self { core: Arc::new(core), runtime: Some(runtime) }, receiver))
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
        while self.core.jobs.is_running() || self.core.calls.load(Ordering::Acquire) > 0 {
            if start.elapsed() >= limit {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
        true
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
