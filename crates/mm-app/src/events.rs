use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_channel::Sender;
use mm_domain::ids::LibraryId;
use tokio::sync::Notify;

use crate::jobs::JobStatus;
use crate::record::{ChangedFile, EndedJob, Record, Recorded, Records};
use crate::watch::Watch;

/// What the UI should look at again. Events of a job come at most five times a second.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEvent {
    /// A job was added, went on or ended.
    Job(JobStatus),
    /// Items of the library are new or different.
    ItemsChanged(LibraryId),
    /// A library was added, changed or removed, or one of its folders went offline or came back.
    LibrariesChanged,
    /// Files were written, moved or put into the trash outside of jobs: `App::take_records` has them.
    FilesChanged,
}

#[derive(Debug, Clone)]
pub(crate) struct Events {
    sender: Sender<AppEvent>,
    changes: Arc<AtomicU64>,
    news: Arc<Notify>,
    watch: Arc<Watch>,
    records: Arc<Mutex<Records>>,
}

impl Events {
    pub fn new(sender: Sender<AppEvent>) -> Self {
        Self { sender, changes: Arc::default(), news: Arc::default(), watch: Arc::default(), records: Arc::default() }
    }

    /// Events that nobody hears.
    pub fn silent() -> Self {
        Self::new(async_channel::unbounded().0)
    }

    /// Never blocks: the channel has no limit. Without a listener the event is lost.
    pub fn send(&self, event: AppEvent) {
        if !matches!(event, AppEvent::Job(_)) {
            self.note_change();
        }
        self.watch.note(&event);
        let _ = self.sender.try_send(event);
    }

    /// Lists show something new although no item changed.
    pub fn show_again(&self, library: LibraryId) {
        let _ = self.sender.try_send(AppEvent::ItemsChanged(library));
    }

    /// To be called before the event that tells how a job ended.
    pub fn record_job(&self, job: EndedJob) {
        self.records().add(Recorded::Job(job));
    }

    /// Sends one event for all files until they are taken.
    pub fn record_file(&self, file: ChangedFile) {
        if self.records().add(Recorded::File(file)) {
            let _ = self.sender.try_send(AppEvent::FilesChanged);
        }
    }

    pub fn take_records(&self) -> Vec<Record> {
        self.records().take()
    }

    fn records(&self) -> MutexGuard<'_, Records> {
        self.records.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What was derived from items, libraries or settings so far is out of date.
    pub fn note_change(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
        self.news.notify_one();
    }

    /// Waits until something changed since the last call. For one listener.
    pub async fn changed(&self) {
        self.news.notified().await;
    }

    pub fn watch(&self) -> &Watch {
        &self.watch
    }

    /// Different after every change.
    pub fn change_count(&self) -> u64 {
        self.changes.load(Ordering::SeqCst)
    }
}
