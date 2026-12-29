use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mm_domain::ids::{JobId, LibraryId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind, JobProgress, JobState};
use tokio::runtime::Handle;

use super::conflict::{conflict, conflicts_with_placing, key, uses_files};
use super::{JobContext, JobStatus, ScanFolder, Stop};
use crate::AppEvent;
use crate::events::Events;
use crate::record::{ChangedFile, ChangedFiles, ERRORS_PER_JOB, EndedJob};
use crate::retry::Task;

/// Jobs of one kind that run at once, over all libraries.
const RUNNING_PER_KIND: usize = 2;
/// Ended jobs that stay in the list.
const ENDED_JOBS: usize = 50;
/// The end of what the programs of one job wrote.
const MOST_OUTPUT: usize = 64 * 1024;

type Work = Box<dyn FnOnce(&JobContext) -> Result<(), Stop> + Send>;

#[derive(Clone)]
pub(crate) struct JobQueue(Arc<Inner>);

struct Inner {
    state: Mutex<State>,
    events: Events,
    runtime: Handle,
}

#[derive(Default)]
struct State {
    /// Oldest first.
    jobs: Vec<Job>,
    last_id: i64,
    is_closed: bool,
}

struct Job {
    status: JobStatus,
    errors: Vec<ItemError>,
    files: ChangedFiles,
    /// What programs of the user wrote.
    output: String,
    cancel: Arc<AtomicBool>,
    /// `None` once it runs.
    work: Option<Work>,
    /// For another try.
    task: Option<Task>,
    /// The library in which it places a file just now.
    placing: Option<LibraryId>,
}

impl JobQueue {
    pub fn new(events: Events, runtime: Handle) -> Self {
        Self(Arc::new(Inner { state: Mutex::default(), events, runtime }))
    }

    /// Adds a job. It runs on a thread of its own, so it may block, as soon as no job it conflicts with is before it.
    /// An error or panic of `work` ends the job as failed.
    pub fn start(
        &self,
        kind: JobKind,
        library: Option<LibraryId>,
        work: impl FnOnce(&JobContext) -> Result<(), Stop> + Send + 'static,
    ) -> JobId {
        let mut state = self.lock();
        let id = self.add(&mut state, kind, library, Vec::new(), false, Box::new(work));
        self.run_next(&mut state);
        id
    }

    /// Like [`Self::start`], for what nobody asked for and that belongs to no library.
    pub fn start_quietly(
        &self,
        kind: JobKind,
        work: impl FnOnce(&JobContext) -> Result<(), Stop> + Send + 'static,
    ) -> JobId {
        let mut state = self.lock();
        let id = self.add(&mut state, kind, None, Vec::new(), true, Box::new(work));
        self.run_next(&mut state);
        id
    }

    /// Like [`Self::start`], but a job of the same kind for the library that still waits is enough. It is
    /// quiet as long as nobody asks for it without `is_quiet`.
    pub fn start_once(
        &self,
        kind: JobKind,
        library: impl Into<Option<LibraryId>>,
        is_quiet: bool,
        work: impl FnOnce(&JobContext) -> Result<(), Stop> + Send + 'static,
    ) -> JobId {
        self.start_once_in(Vec::new(), kind, library, is_quiet, work)
    }

    /// [`Self::start_once`] for some folders; `work` finds them in [`JobContext::folders`]. A waiting job for the whole
    /// library is enough, and one for other folders takes these as well.
    pub fn start_once_in(
        &self,
        folders: Vec<ScanFolder>,
        kind: JobKind,
        library: impl Into<Option<LibraryId>>,
        is_quiet: bool,
        work: impl FnOnce(&JobContext) -> Result<(), Stop> + Send + 'static,
    ) -> JobId {
        let library = library.into();
        let is_enough = |job: &&mut Job| {
            let progress = &job.status.progress;
            progress.state == JobState::Queued
                && progress.kind == kind
                && job.status.library == library
                && (job.status.folders.is_empty() || !folders.is_empty())
        };
        let mut state = self.lock();
        if let Some(waiting) = state.jobs.iter_mut().filter(is_enough).min_by_key(|job| !job.status.folders.is_empty())
        {
            let status = &mut waiting.status;
            status.is_quiet &= is_quiet;
            status.wants_answer |= !folders.is_empty();
            if !status.folders.is_empty() {
                let more: Vec<_> = folders.into_iter().filter(|folder| !status.folders.contains(folder)).collect();
                status.folders.extend(more);
                self.0.events.send(AppEvent::Job(status.clone()));
            }
            return status.progress.id;
        }
        let id = self.add(&mut state, kind, library, folders, is_quiet, Box::new(work));
        self.run_next(&mut state);
        id
    }

    pub fn statuses(&self) -> Vec<JobStatus> {
        self.lock().jobs.iter().map(|job| job.status.clone()).collect()
    }

    pub(super) fn is_quiet(&self, id: JobId) -> bool {
        self.lock().find(id).is_some_and(|job| job.status.is_quiet)
    }

    pub fn folders(&self, id: JobId) -> Vec<ScanFolder> {
        self.lock().find(id).map_or_default(|job| job.status.folders.clone())
    }

    pub(super) fn note_news(&self, id: JobId) {
        if let Some(job) = self.lock().find(id) {
            job.status.has_news = true;
        }
    }

    pub(super) fn say_aloud(&self, id: JobId) {
        if let Some(job) = self.lock().find(id) {
            job.status.is_quiet = false;
        }
    }

    pub fn errors(&self, id: JobId) -> Vec<ItemError> {
        self.lock().find(id).map_or_default(|job| job.errors.clone())
    }

    pub fn output(&self, id: JobId) -> String {
        self.lock().find(id).map_or_default(|job| job.output.clone())
    }

    pub(super) fn add_output(&self, id: JobId, text: &str) {
        if let Some(job) = self.lock().find(id) {
            job.output.push_str(text);
            let surplus = job.output.ceil_char_boundary(job.output.len().saturating_sub(MOST_OUTPUT));
            job.output.drain(..surplus);
        }
    }

    /// Remembers what the job does, for [`Self::task`].
    pub fn keep_task(&self, id: JobId, task: Task) {
        if let Some(job) = self.lock().find(id) {
            job.task = Some(task);
        }
    }

    /// What an ended job did, and its errors.
    pub fn task(&self, id: JobId) -> Option<(Task, Vec<ItemError>)> {
        let mut state = self.lock();
        let job = state.find(id).filter(|job| !is_active(job))?;
        Some((job.task.clone()?, job.errors.clone()))
    }

    pub fn cancel(&self, id: JobId) {
        self.cancel_where(|job| job.status.progress.id == id);
    }

    /// Forgets a job that has ended.
    pub fn dismiss(&self, id: JobId) {
        self.lock().jobs.retain(|job| is_active(job) || job.status.progress.id != id);
    }

    pub fn cancel_library(&self, library: LibraryId) {
        self.cancel_where(|job| job.status.library == Some(library));
    }

    /// Cancels everything and takes no more jobs.
    pub fn close(&self) {
        self.lock().is_closed = true;
        self.cancel_where(|_| true);
    }

    fn cancel_where(&self, is_meant: impl Fn(&Job) -> bool) {
        let mut state = self.lock();
        let mut dropped = Vec::new();
        for job in state.jobs.iter_mut().filter(|job| is_meant(job)) {
            job.cancel.store(true, Ordering::Relaxed);
            if job.status.progress.state == JobState::Queued {
                dropped.push(job.work.take());
                job.status.progress.state = JobState::Cancelled;
                self.0.events.record_job(job.ended());
                self.0.events.send(AppEvent::Job(job.status.clone()));
            }
        }
        self.run_next(&mut state);
        drop(state);
        drop(dropped);
    }

    /// The job counts its errors itself, because progress goes to the UI less often.
    pub(super) fn update(&self, id: JobId, change: impl FnOnce(&mut JobProgress)) {
        if let Some(job) = self.lock().find(id) {
            change(&mut job.status.progress);
            if !is_active(job) {
                self.0.events.record_job(job.ended());
            }
            self.0.events.send(AppEvent::Job(job.status.clone()));
        }
    }

    pub(super) fn add_error(&self, id: JobId, error: ItemError) {
        if let Some(job) = self.lock().find(id) {
            if !error.code.is_hint() {
                job.status.progress.error_count = job.status.progress.error_count.saturating_add(1);
            }
            job.errors.push(error);
        }
    }

    /// Gives the file back when the job does not run any more.
    pub fn add_file(&self, id: JobId, file: ChangedFile) -> Option<ChangedFile> {
        let mut state = self.lock();
        let Some(job) = state.find(id).filter(|job| is_active(job)) else { return Some(file) };
        job.files.add(file);
        None
    }

    /// Keeps the jobs that need all files of a library from starting, until [`Self::end_placing`]. `false` while one of
    /// them runs; those that wait do not matter, or a long queue would hold up a job that is almost done.
    pub(super) fn begin_placing(&self, id: JobId, library: LibraryId) -> bool {
        let mut state = self.lock();
        let is_running = |job: &Job| job.status.progress.state == JobState::Running;
        if state.jobs.iter().any(|job| is_running(job) && conflicts_with_placing(key(&job.status), library)) {
            return false;
        }
        if let Some(job) = state.find(id) {
            job.placing = Some(library);
        }
        true
    }

    pub(super) fn end_placing(&self, id: JobId) {
        let mut state = self.lock();
        if let Some(job) = state.find(id) {
            job.placing = None;
        }
        self.run_next(&mut state);
    }

    /// Whether a job of this kind would have to wait for another one of the library.
    pub fn is_blocked(&self, kind: JobKind, library: LibraryId) -> bool {
        let wanted = (kind, Some(library));
        self.lock().jobs.iter().any(|job| is_active(job) && conflict(key(&job.status), wanted))
    }

    /// Whether a job that can change files waits or runs. Trailers only count while one is placed.
    pub fn is_busy(&self) -> bool {
        let uses_files = |job: &Job| job.placing.is_some() || uses_files(job.status.progress.kind);
        self.lock().jobs.iter().any(|job| is_active(job) && uses_files(job))
    }

    /// Whether a job of this kind waits or runs.
    pub fn has(&self, kind: JobKind) -> bool {
        self.lock().jobs.iter().any(|job| is_active(job) && job.status.progress.kind == kind)
    }

    pub fn is_running(&self) -> bool {
        self.lock().jobs.iter().any(|job| job.status.progress.state == JobState::Running)
    }

    /// For blocking threads that wait for the network.
    pub fn is_closed(&self) -> bool {
        self.lock().is_closed
    }

    pub fn runtime(&self) -> &Handle {
        &self.0.runtime
    }

    pub(super) fn send(&self, event: AppEvent) {
        self.0.events.send(event);
    }

    fn add(
        &self,
        state: &mut State,
        kind: JobKind,
        library: Option<LibraryId>,
        folders: Vec<ScanFolder>,
        is_quiet: bool,
        work: Work,
    ) -> JobId {
        state.last_id += 1;
        let id = JobId(state.last_id);
        let job_state = if state.is_closed { JobState::Cancelled } else { JobState::Queued };
        let progress = JobProgress {
            id,
            kind,
            state: job_state,
            done: 0,
            total: None,
            current: None,
            error_count: 0,
            seconds_left: None,
            is_paused: false,
        };
        let status =
            JobStatus { progress, library, is_quiet, wants_answer: !folders.is_empty(), folders, has_news: false };
        self.0.events.send(AppEvent::Job(status.clone()));
        let work = (!state.is_closed).then_some(work);
        state.jobs.push(Job {
            status,
            errors: Vec::new(),
            files: ChangedFiles::default(),
            output: String::new(),
            cancel: Arc::default(),
            work,
            task: None,
            placing: None,
        });
        id
    }

    fn run_next(&self, state: &mut State) {
        for index in 0..state.jobs.len() {
            if !state.can_run(index) {
                continue;
            }
            let job = &mut state.jobs[index];
            let Some(work) = job.work.take() else { continue };
            job.status.progress.state = JobState::Running;
            self.0.events.send(AppEvent::Job(job.status.clone()));
            let context = JobContext::new(job.status.progress.id, self.clone(), Arc::clone(&job.cancel));
            let queue = self.clone();
            self.0.runtime.spawn_blocking(move || queue.run(&context, work));
        }
    }

    fn run(&self, context: &JobContext, work: Work) {
        let result = catch_unwind(AssertUnwindSafe(|| work(context))).unwrap_or_else(|panic| {
            tracing::error!(panic = panic_text(&*panic), "a job panicked");
            Err(Stop::failed("", ErrorCode::Internal))
        });
        let end = match result {
            Ok(()) => JobState::Done,
            // Whatever went wrong after a cancel is a result of it, e.g. a library that is gone.
            Err(_) if context.is_cancelled() => JobState::Cancelled,
            Err(Stop::Cancelled) => JobState::Cancelled,
            Err(Stop::Failed(error)) => {
                context.report(error);
                JobState::Failed
            }
        };
        context.finish(end);
        let mut state = self.lock();
        if let Some(job) = state.find(context.id()).filter(|job| end == JobState::Done && job.errors.is_empty()) {
            job.task = None;
        }
        state.forget_old();
        self.run_next(&mut state);
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Job {
    /// All that is worth remembering, before anybody can dismiss it.
    fn ended(&mut self) -> EndedJob {
        let errors = self.errors.iter().take(ERRORS_PER_JOB).cloned().collect();
        EndedJob { status: self.status.clone(), errors, files: std::mem::take(&mut self.files) }
    }
}

impl State {
    fn find(&mut self, id: JobId) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|job| job.status.progress.id == id)
    }

    fn can_run(&self, index: usize) -> bool {
        let status = &self.jobs[index].status;
        let kind = status.progress.kind;
        let running = |job: &&Job| job.status.progress.state == JobState::Running;
        // Jobs that conflict run in the order they were added.
        status.progress.state == JobState::Queued
            && self.jobs.iter().filter(running).filter(|job| job.status.progress.kind == kind).count()
                < RUNNING_PER_KIND
            && !self.jobs[..index].iter().any(|job| is_active(job) && conflict(key(&job.status), key(status)))
            && !self.jobs.iter().filter(running).any(|job| {
                conflict(key(&job.status), key(status))
                    || job.placing.is_some_and(|library| conflicts_with_placing(key(status), library))
            })
    }

    fn forget_old(&mut self) {
        let mut surplus = self.jobs.iter().filter(|job| !is_active(job)).count().saturating_sub(ENDED_JOBS);
        // What nobody asked for goes first, before failed jobs that the user may want to try again.
        let groups: [fn(&Job) -> bool; 3] =
            [|job| job.status.is_quiet && job.errors.is_empty(), |job| job.status.is_quiet, |_| true];
        for is_meant in groups {
            self.jobs.retain(|job| {
                let is_surplus = surplus > 0 && !is_active(job) && is_meant(job);
                surplus -= usize::from(is_surplus);
                !is_surplus
            });
        }
    }
}

fn is_active(job: &Job) -> bool {
    matches!(job.status.progress.state, JobState::Queued | JobState::Running)
}

pub(super) fn panic_text(panic: &(dyn Any + Send)) -> &str {
    let text = panic.downcast_ref::<&str>().copied();
    text.or_else(|| panic.downcast_ref::<String>().map(String::as_str)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use async_channel::Receiver;
    use tokio::runtime::Runtime;

    use super::*;

    use JobState::{Queued, Running};

    const A: LibraryId = LibraryId(1);
    const B: LibraryId = LibraryId(2);

    fn queue() -> (Runtime, JobQueue, Receiver<AppEvent>) {
        let runtime = Runtime::new().unwrap();
        let (sender, events) = async_channel::unbounded();
        let queue = JobQueue::new(Events::new(sender), runtime.handle().clone());
        (runtime, queue, events)
    }

    fn state(queue: &JobQueue, id: JobId) -> JobState {
        queue.statuses().iter().find(|job| job.progress.id == id).unwrap().progress.state
    }

    fn wait_for(queue: &JobQueue, id: JobId, wanted: JobState) {
        let start = Instant::now();
        while state(queue, id) != wanted {
            assert!(start.elapsed() < Duration::from_secs(10), "still {:?}", state(queue, id));
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// A job that runs until the sender is dropped.
    fn blocked(queue: &JobQueue, kind: JobKind, library: LibraryId) -> (JobId, mpsc::Sender<()>) {
        let (sender, receiver) = mpsc::channel::<()>();
        let id = queue.start(kind, Some(library), move |_| {
            let _ = receiver.recv();
            Ok(())
        });
        (id, sender)
    }

    #[test]
    fn a_new_step_is_shown_at_once() {
        let (_runtime, queue, _events) = queue();
        let (end, ended) = mpsc::channel::<()>();
        let scan = queue.start(JobKind::Scan, Some(A), move |job| {
            job.set_progress(300, None, String::new);
            job.set_progress(0, Some(120), String::new);
            let _ = ended.recv();
            Ok(())
        });
        let start = Instant::now();
        let progress = || queue.statuses().iter().find(|job| job.progress.id == scan).unwrap().progress.clone();
        while progress().total.is_none() {
            assert!(start.elapsed() < Duration::from_secs(10), "still the files of the step before");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(progress().done, 0);
        drop(end);
    }

    #[test]
    fn a_rename_has_the_files_of_its_library_for_itself() {
        let (_runtime, queue, _events) = queue();
        let (rename, end_rename) = blocked(&queue, JobKind::Rename, A);
        let writers = [JobKind::Scrape, JobKind::Artwork, JobKind::Change, JobKind::Nfo];
        let writers = writers.map(|kind| blocked(&queue, kind, A));
        let (scan, _end_scan) = blocked(&queue, JobKind::Scan, A);
        let (probe, _end_probe) = blocked(&queue, JobKind::Probe, A);
        let (other, _end_other) = blocked(&queue, JobKind::Scrape, B);

        for (writer, _) in &writers {
            assert_eq!(state(&queue, *writer), Queued);
        }
        assert_eq!([rename, scan, probe, other].map(|id| state(&queue, id)), [Running, Queued, Running, Running]);
        drop(end_rename);
        // A long scrape does not hold up a small change.
        for (writer, _) in &writers {
            wait_for(&queue, *writer, Running);
        }
        assert_eq!(state(&queue, scan), Queued);
        drop(writers);
        wait_for(&queue, scan, Running);
    }

    #[test]
    fn trailers_hold_the_files_only_while_one_is_placed() {
        let (_runtime, queue, _events) = queue();
        let ((load, loaded), (place, placed)) = (mpsc::channel::<()>(), mpsc::channel::<()>());
        let (start_placing, is_placing) = mpsc::channel::<()>();
        let trailers = queue.start(JobKind::Trailers, Some(A), move |job| {
            let _ = loaded.recv();
            job.place(A, || {
                start_placing.send(()).unwrap();
                let _ = placed.recv();
            })
        });
        // It does not wait for the download.
        let (scan, end_scan) = blocked(&queue, JobKind::Scan, A);
        wait_for(&queue, scan, Running);
        drop(load);
        assert!(is_placing.recv_timeout(Duration::from_millis(300)).is_err(), "the scan still runs");
        drop(end_scan);
        is_placing.recv_timeout(Duration::from_secs(10)).unwrap();

        let (rename, _end) = blocked(&queue, JobKind::Rename, A);
        let (other, _end) = blocked(&queue, JobKind::Rename, B);
        assert_eq!([rename, other].map(|id| state(&queue, id)), [Queued, Running]);
        drop(place);
        wait_for(&queue, rename, Running);
        wait_for(&queue, trailers, JobState::Done);
    }

    #[test]
    fn a_panic_or_an_error_ends_only_its_own_job() {
        let (_runtime, queue, _events) = queue();
        let panics = queue.start(JobKind::Scan, Some(A), |_| panic!("a bug"));
        let fails = queue.start(JobKind::Scan, Some(A), |_| Err(Stop::failed("ffprobe", ErrorCode::ToolMissing)));
        let works = queue.start(JobKind::Scan, Some(A), |job| {
            assert_eq!(job.guard("bad item", || -> u8 { panic!("a bug") }), None);
            Ok(())
        });
        wait_for(&queue, works, JobState::Done);
        assert_eq!([panics, fails].map(|id| state(&queue, id)), [JobState::Failed; 2]);
        let error_of = |id| queue.errors(id).pop().map(|error| (error.label, error.code)).unwrap();
        assert_eq!(error_of(panics), (String::new(), ErrorCode::Internal));
        assert_eq!(error_of(fails), ("ffprobe".to_owned(), ErrorCode::ToolMissing));
        assert_eq!(error_of(works), ("bad item".to_owned(), ErrorCode::Internal));
    }

    #[test]
    fn cancelling_stops_running_and_waiting_jobs() {
        let (_runtime, queue, _events) = queue();
        let work = |job: &JobContext| loop {
            job.check()?;
            std::thread::yield_now();
        };
        let running = queue.start_once(JobKind::Scan, A, false, work);
        let waiting = queue.start_once(JobKind::Scan, A, false, work);
        assert_eq!(queue.start_once(JobKind::Scan, A, false, work), waiting);

        queue.cancel(waiting);
        assert_eq!([running, waiting].map(|id| state(&queue, id)), [JobState::Running, JobState::Cancelled]);
        queue.close();
        wait_for(&queue, running, JobState::Cancelled);
        assert_eq!(state(&queue, queue.start(JobKind::Scan, None, |_| Ok(()))), JobState::Cancelled);
    }

    #[test]
    fn scans_of_many_libraries_take_turns_and_are_quiet_until_somebody_asks() {
        let (_runtime, queue, _events) = queue();
        let (_first, end) = blocked(&queue, JobKind::Scan, LibraryId(8));
        let (_second, _end) = blocked(&queue, JobKind::Scan, LibraryId(9));
        let start = |is_quiet| queue.start_once(JobKind::Scan, A, is_quiet, |_| Ok(()));
        let is_quiet = |id| queue.statuses().iter().any(|job| job.progress.id == id && job.is_quiet);
        let third = start(true);
        assert_eq!((state(&queue, third), is_quiet(third)), (Queued, true));
        assert_eq!((start(false), start(true)), (third, third));
        assert!(!is_quiet(third));
        drop(end);
        wait_for(&queue, third, JobState::Done);
    }

    #[test]
    fn a_waiting_scan_takes_more_folders_and_never_loses_one() {
        let (_runtime, queue, _events) = queue();
        let (_running, end) = blocked(&queue, JobKind::Scan, A);
        let folder = |name: &str| ScanFolder { path: name.into(), is_loose: false };
        let start = |names: &[&str]| {
            let folders = names.iter().map(|name| folder(name)).collect();
            queue.start_once_in(folders, JobKind::Scan, A, false, |_| Ok(()))
        };
        let some = start(&["Heat"]);
        assert_eq!(start(&["Alien", "Heat"]), some);
        let all = start(&[]);
        assert_ne!(all, some, "it does not stop at the folders");
        assert_eq!((start(&["Up"]), start(&[])), (all, all), "the whole library has every folder");
        assert!(queue.statuses().iter().any(|job| job.progress.id == all && job.wants_answer));
        assert_eq!((queue.folders(some), queue.folders(all)), (vec![folder("Heat"), folder("Alien")], vec![]));
        drop(end);
        wait_for(&queue, all, JobState::Done);
        assert_eq!(state(&queue, some), JobState::Done);
    }

    #[test]
    fn scans_that_nobody_asked_for_do_not_push_out_failed_jobs() {
        let (_runtime, queue, _events) = queue();
        let failed = queue.start(JobKind::Scrape, Some(A), |_| Err(Stop::failed("Heat", ErrorCode::Network)));
        wait_for(&queue, failed, JobState::Failed);
        for number in 0..2 * ENDED_JOBS {
            let scan = queue.start_once(JobKind::Scan, A, true, move |job| {
                if number % 2 == 0 { Err(Stop::failed("", ErrorCode::PermissionDenied)) } else { job.check() }
            });
            while queue.statuses().iter().any(|job| job.progress.id == scan && !has_ended(job)) {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        assert_eq!(queue.errors(failed).len(), 1);
        assert!(queue.statuses().len() <= ENDED_JOBS + 1);
    }

    fn has_ended(job: &JobStatus) -> bool {
        !matches!(job.progress.state, Queued | Running)
    }

    #[test]
    fn progress_is_throttled_but_its_end_is_exact() {
        let (_runtime, queue, events) = queue();
        let id = queue.start(JobKind::Scrape, Some(A), |job| {
            for _ in 0..10_000 {
                job.items_changed(A);
                job.advance(String::new);
            }
            Ok(())
        });
        wait_for(&queue, id, JobState::Done);
        let mut received = Vec::new();
        while let Ok(event) = events.try_recv() {
            received.push(event);
        }
        assert!(received.len() < 50, "{}", received.len());
        let Some(AppEvent::Job(last)) = received.last() else { panic!("{received:?}") };
        assert_eq!((last.progress.done, last.progress.state), (10_000, JobState::Done));
        assert_eq!(received[received.len() - 2], AppEvent::ItemsChanged(A));
    }
}
