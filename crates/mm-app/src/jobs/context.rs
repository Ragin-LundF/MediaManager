use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use mm_domain::ids::{JobId, LibraryId};
use mm_domain::jobs::{ErrorCode, ItemError, JobProgress, JobState};
use tokio::time::timeout;

use super::queue::panic_text;
use super::{JobQueue, ScanFolder, Stop};
use crate::AppEvent;

/// How long a cancelled job may wait on.
const CANCEL_INTERVAL: Duration = Duration::from_millis(100);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);
/// A list is loaded again for each of these events.
const ITEMS_INTERVAL: Duration = Duration::from_millis(500);

/// What a running job reports to, and where it learns that it shall stop. Usable from several threads.
pub(crate) struct JobContext {
    id: JobId,
    queue: JobQueue,
    cancel: Arc<AtomicBool>,
    live: Mutex<Live>,
}

#[derive(Default)]
struct Live {
    done: u32,
    total: Option<u32>,
    current: Option<String>,
    seconds_left: Option<u32>,
    /// Threads that wait for a service with too much to do.
    pauses: usize,
    progress_sent: Option<Instant>,
    /// Libraries with changes the UI does not know yet.
    changed: Vec<LibraryId>,
    changes_sent: Option<Instant>,
}

impl JobContext {
    pub(super) fn new(id: JobId, queue: JobQueue, cancel: Arc<AtomicBool>) -> Self {
        Self { id, queue, cancel, live: Mutex::default() }
    }

    pub fn id(&self) -> JobId {
        self.id
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn is_quiet(&self) -> bool {
        self.queue.is_quiet(self.id)
    }

    /// What a scan is limited to.
    pub fn folders(&self) -> Vec<ScanFolder> {
        self.queue.folders(self.id)
    }

    /// A scan stored something new.
    pub fn note_news(&self) {
        self.queue.note_news(self.id);
    }

    /// The user hears how it ends although nobody asked for it.
    pub fn say_aloud(&self) {
        self.queue.say_aloud(self.id);
    }

    /// For calls that stop on a flag.
    pub fn cancel_flag(&self) -> &AtomicBool {
        &self.cancel
    }

    /// To be asked between two items.
    pub fn check(&self) -> Result<(), Stop> {
        if self.is_cancelled() { Err(Stop::Cancelled) } else { Ok(()) }
    }

    /// Waits for the network. A cancelled job drops the request.
    pub fn wait<T>(&self, work: impl Future<Output = T>) -> Result<T, Stop> {
        self.queue.runtime().block_on(async {
            let mut work = pin!(work);
            loop {
                self.check()?;
                if let Ok(result) = timeout(CANCEL_INTERVAL, work.as_mut()).await {
                    return Ok(result);
                }
            }
        })
    }

    /// Runs `work` while no scan, rename or trash of the library does, for jobs that do not hold its files all the time.
    pub fn place<T>(&self, library: LibraryId, work: impl FnOnce() -> T) -> Result<T, Stop> {
        while !self.queue.begin_placing(self.id, library) {
            self.check()?;
            thread::sleep(CANCEL_INTERVAL);
        }
        let _end = Placing(self);
        Ok(work())
    }

    pub fn set_progress(&self, done: u32, total: Option<u32>, current: impl FnOnce() -> String) {
        let mut live = self.lock();
        // Another step begins: the numbers of the last one say nothing about it.
        if live.total != total {
            live.progress_sent = None;
        }
        (live.done, live.total) = (done, total);
        self.show(&mut live, current);
    }

    /// How far the item in work is.
    pub fn set_current(&self, current: impl FnOnce() -> String) {
        self.show(&mut self.lock(), current);
    }

    /// One more item is done. `label` is only called when it is shown.
    pub fn advance(&self, label: impl FnOnce() -> String) {
        let mut live = self.lock();
        live.done = live.done.saturating_add(1);
        self.show(&mut live, label);
    }

    /// It is shown with the next progress.
    pub fn set_seconds_left(&self, seconds: u32) {
        self.lock().seconds_left = Some(seconds);
    }

    /// Tells the user that the job waits, until the end of the returned value.
    pub fn pause(&self) -> impl Drop {
        self.count_pauses(|pauses| pauses + 1);
        Pause(self)
    }

    /// At once, because nothing else may come for minutes.
    fn count_pauses(&self, count: impl FnOnce(usize) -> usize) {
        let mut live = self.lock();
        live.pauses = count(live.pauses);
        self.queue.update(self.id, |progress| live.write_to(progress));
    }

    /// Notes what went wrong with one item. The job goes on.
    pub fn report(&self, error: ItemError) {
        self.queue.add_error(self.id, error);
    }

    /// Keeps what a program of the user wrote, for who wants to see it.
    pub fn add_output(&self, text: &str) {
        self.queue.add_output(self.id, text);
    }

    /// Runs the work on one item; a panic becomes an error of this item.
    pub fn guard<T>(&self, label: &str, work: impl FnOnce() -> T) -> Option<T> {
        catch_unwind(AssertUnwindSafe(work))
            .map_err(|panic| {
                tracing::error!(label, panic = panic_text(&*panic), "an item made the job panic");
                self.report(ItemError { item: None, label: label.to_owned(), code: ErrorCode::Internal });
            })
            .ok()
    }

    /// Tells the UI, not too often, that a list is different.
    pub fn items_changed(&self, library: LibraryId) {
        let mut live = self.lock();
        if !live.changed.contains(&library) {
            live.changed.push(library);
        }
        if is_due(live.changes_sent, ITEMS_INTERVAL) {
            self.send_changes(&mut live);
        }
    }

    pub(super) fn finish(&self, end: JobState) {
        let mut live = self.lock();
        self.send_changes(&mut live);
        self.queue.update(self.id, |progress| {
            live.write_to(progress);
            (progress.current, progress.seconds_left, progress.is_paused) = (None, None, false);
            progress.state = end;
        });
    }

    fn show(&self, live: &mut Live, current: impl FnOnce() -> String) {
        if is_due(live.progress_sent, PROGRESS_INTERVAL) {
            live.progress_sent = Some(Instant::now());
            live.current = Some(current());
            self.queue.update(self.id, |progress| live.write_to(progress));
        }
    }

    fn send_changes(&self, live: &mut Live) {
        live.changes_sent = Some(Instant::now());
        for library in live.changed.drain(..) {
            self.queue.send(AppEvent::ItemsChanged(library));
        }
    }

    fn lock(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Also when the work panics.
struct Placing<'a>(&'a JobContext);

impl Drop for Placing<'_> {
    fn drop(&mut self) {
        self.0.queue.end_placing(self.0.id);
    }
}

struct Pause<'a>(&'a JobContext);

impl Drop for Pause<'_> {
    fn drop(&mut self) {
        self.0.count_pauses(|pauses| pauses - 1);
    }
}

impl Live {
    fn write_to(&self, progress: &mut JobProgress) {
        progress.done = self.done;
        progress.total = self.total;
        progress.current.clone_from(&self.current);
        progress.seconds_left = self.seconds_left;
        progress.is_paused = self.pauses > 0;
    }
}

fn is_due(last: Option<Instant>, interval: Duration) -> bool {
    last.is_none_or(|last| last.elapsed() >= interval)
}
