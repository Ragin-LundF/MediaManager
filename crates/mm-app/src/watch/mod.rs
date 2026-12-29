//! Scans by itself: when something changes in the folders of a library, and in the interval the user wants.
//!
//! One thread sleeps until the system reports a change, a job ends or a scan is due; it never looks into folders to find
//! out, except whether one that is away is back. Changes of the app itself need no list: before a scan, the reported
//! paths are compared with what the library knows of them, and the app stores what it writes.

mod folders;
mod timing;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use mm_domain::ids::{JobId, LibraryId, RootId, Timestamp};
use mm_domain::jobs::{JobKind, JobState};
use mm_domain::library::Library;
use mm_domain::settings::ScanSettings;
use mm_scan::ScanRequest;

use crate::app::{Core, now};
use crate::{App, AppEvent, JobStatus, scan};
use folders::{Folders, Touched};
pub use timing::Patience;
use timing::{PAUSE, Pending, until_due};

/// Timers stand still while the computer sleeps, so the clock is looked at again after this time. So are folders that are
/// away: the system does not report that a drive is back.
const CLOCK_CHECK: Duration = Duration::from_mins(1);

enum Signal {
    Files(notify::Result<notify::Event>),
    /// Libraries or settings are different.
    Refresh,
    JobEnded(JobStatus),
    Stop,
}

/// The line to the thread that watches; nothing listens before [`App::scan_by_itself`].
#[derive(Debug, Default)]
pub(crate) struct Watch {
    signals: OnceLock<Sender<Signal>>,
    is_stopped: AtomicBool,
}

impl Watch {
    pub fn note(&self, event: &AppEvent) {
        match event {
            AppEvent::LibrariesChanged => self.refresh(),
            AppEvent::Job(job) if !matches!(job.progress.state, JobState::Queued | JobState::Running) => {
                self.send(Signal::JobEnded(job.clone()));
            }
            _ => {}
        }
    }

    pub fn refresh(&self) {
        self.send(Signal::Refresh);
    }

    pub fn stop(&self) {
        self.is_stopped.store(true, Ordering::Relaxed);
        self.send(Signal::Stop);
    }

    fn send(&self, signal: Signal) {
        if let Some(signals) = self.signals.get() {
            let _ = signals.send(signal);
        }
    }
}

impl App {
    /// From now on scans libraries when their folders change and when the interval of the settings has passed since
    /// `last_scans`. Follows changes of settings and libraries. To be called once.
    pub fn scan_by_itself(&self, last_scans: HashMap<LibraryId, Timestamp>, patience: Patience) {
        if self.core.offline.is_some() {
            return;
        }
        let (sender, signals) = mpsc::channel();
        if self.core.events.watch().signals.set(sender.clone()).is_err() {
            return;
        }
        let watcher = Watcher::new(Arc::clone(&self.core), sender, last_scans, patience);
        self.core.jobs.runtime().spawn_blocking(move || watcher.run(&signals));
    }
}

struct Watcher {
    core: Arc<Core>,
    patience: Patience,
    folders: Folders,
    libraries: Vec<Library>,
    settings: ScanSettings,
    needs_refresh: bool,
    /// Without what the last scan was started for.
    pending: HashMap<LibraryId, Pending>,
    /// Scans that this started and that have not ended.
    started: HashSet<JobId>,
    /// Those that did not get to their end are owed to these libraries.
    owed: HashSet<LibraryId>,
    /// Nothing starts by itself before this time, or whoever cancels a scan would have to do it over and over.
    held: HashMap<LibraryId, Instant>,
    last_scans: HashMap<LibraryId, Timestamp>,
    /// Folders the last scan could not reach.
    offline: HashSet<RootId>,
    /// Those of them that are back and had their scan. One that stays unreadable gets no second one.
    returned: HashSet<RootId>,
}

impl Watcher {
    fn new(
        core: Arc<Core>,
        sender: Sender<Signal>,
        last_scans: HashMap<LibraryId, Timestamp>,
        patience: Patience,
    ) -> Self {
        Self {
            core,
            patience,
            folders: Folders::new(sender),
            libraries: Vec::new(),
            settings: ScanSettings::default(),
            needs_refresh: true,
            pending: HashMap::new(),
            started: HashSet::new(),
            owed: HashSet::new(),
            held: HashMap::new(),
            last_scans,
            offline: HashSet::new(),
            returned: HashSet::new(),
        }
    }

    fn run(mut self, signals: &Receiver<Signal>) {
        while !self.is_stopped() {
            let first = match self.work(Instant::now(), now()) {
                Some(pause) => match signals.recv_timeout(pause) {
                    Err(RecvTimeoutError::Disconnected) => return,
                    received => received.ok(),
                },
                None => match signals.recv() {
                    Ok(signal) => Some(signal),
                    Err(_) => return,
                },
            };
            for signal in first.into_iter().chain(signals.try_iter()) {
                self.take(signal, Instant::now(), now());
            }
        }
    }

    fn is_stopped(&self) -> bool {
        self.core.events.watch().is_stopped.load(Ordering::Relaxed)
    }

    fn take(&mut self, signal: Signal, now: Instant, clock: Timestamp) {
        match signal {
            Signal::Files(Ok(event)) => {
                for (library, touched) in folders::touched(&event, &self.libraries) {
                    // Its folder may be another one now, or gone.
                    self.needs_refresh |= touched == Touched::Everything;
                    self.pending.entry(library).or_insert_with(|| Pending::new(now)).add(touched, now);
                }
            }
            Signal::Files(Err(error)) => {
                tracing::warn!(%error, "a change in a folder may be missed");
                for library in folders::around(&error.paths, &self.libraries) {
                    self.pending.entry(library).or_insert_with(|| Pending::new(now)).add_unknown(now);
                }
            }
            Signal::Refresh => self.needs_refresh = true,
            Signal::JobEnded(job) => {
                // A scan of some folders says nothing about the others.
                if let (JobKind::Scan, Some(library), []) = (job.progress.kind, job.library, &job.folders[..]) {
                    let is_own = self.started.remove(&job.progress.id);
                    if job.progress.state == JobState::Done {
                        self.last_scans.insert(library, clock);
                        self.owed.remove(&library);
                        self.held.remove(&library);
                    } else {
                        self.held.insert(library, now + PAUSE);
                        if is_own {
                            self.owed.insert(library);
                        }
                    }
                    // It may have found a folder that was away.
                    self.needs_refresh = true;
                }
            }
            Signal::Stop => {}
        }
    }

    /// Starts the scans that are due and tells when to look again; `None` waits for the next signal.
    fn work(&mut self, now: Instant, clock: Timestamp) -> Option<Duration> {
        if std::mem::take(&mut self.needs_refresh)
            && let Err(error) = self.refresh(clock)
        {
            tracing::error!(%error, "libraries for watching not loaded");
        }
        let mut pause: Option<Duration> = None;
        let mut wait = |time: Duration| pause = Some(pause.map_or(time, |pause| pause.min(time)));
        let mut due = Vec::new();
        for library in &self.libraries {
            // The end of the job is a signal.
            if self.core.jobs.is_blocked(JobKind::Scan, library.id) {
                continue;
            }
            if let Some(left) = self.held.get(&library.id).map(|end| end.saturating_duration_since(now))
                && !left.is_zero()
            {
                wait(left);
                continue;
            }
            if self.settings.watch_folders || self.settings.interval.duration().is_some() {
                let mut is_back = false;
                for root in library.roots.iter().filter(|root| self.offline.contains(&root.id)) {
                    wait(CLOCK_CHECK);
                    if root.path.is_dir() {
                        is_back |= self.returned.insert(root.id);
                    } else {
                        self.returned.remove(&root.id);
                    }
                }
                if is_back || self.owed.contains(&library.id) {
                    due.push(library.id);
                    continue;
                }
            }
            if let Some(interval) = self.settings.interval.duration() {
                let last = self.last_scans.get(&library.id).copied().unwrap_or(clock);
                let left = until_due(last, interval, clock);
                if left.is_zero() {
                    due.push(library.id);
                    continue;
                }
                wait(left.min(CLOCK_CHECK));
            }
            let Some(pending) = self.pending.get(&library.id) else { continue };
            let end = pending.due(&self.patience);
            if end > now {
                wait(end - now);
            } else if self.is_worth_a_scan(library, pending) && !self.is_stopped() {
                due.push(library.id);
            } else {
                self.pending.remove(&library.id);
            }
        }
        for library in due {
            self.pending.remove(&library);
            self.started.insert(scan::start_quietly(&self.core, library));
        }
        pause
    }

    fn refresh(&mut self, clock: Timestamp) -> mm_store::Result<()> {
        self.libraries = self.core.store.libraries()?;
        self.settings = self.core.store.settings()?.scan;
        self.offline = self.core.store.offline_roots()?;
        self.returned.retain(|root| self.offline.contains(root));
        let ids: HashSet<LibraryId> = self.libraries.iter().map(|library| library.id).collect();
        self.pending.retain(|id, _| ids.contains(id) && self.settings.watch_folders);
        self.last_scans.retain(|id, _| ids.contains(id));
        // Whoever adds a library scans it.
        for id in ids {
            self.last_scans.entry(id).or_insert(clock);
        }
        let watched = self.libraries.iter().filter(|_| self.settings.watch_folders);
        self.folders.follow(watched.flat_map(|library| &library.roots).map(|root| root.path.clone()).collect());
        Ok(())
    }

    fn is_worth_a_scan(&self, library: &Library, pending: &Pending) -> bool {
        self.is_changed(library, pending).unwrap_or_else(|error| {
            tracing::error!(%error, "changes in a folder cannot be compared");
            true
        })
    }

    fn is_changed(&self, library: &Library, pending: &Pending) -> mm_store::Result<bool> {
        let (known, unassigned, offline) = {
            // Whoever writes a file holds this until it is stored.
            let _changes = self.core.change_items();
            let store = &self.core.store;
            (store.known_files(library.id)?, store.unassigned_videos(library.id)?, store.offline_roots()?)
        };
        Ok(library.roots.iter().any(|root| {
            let paths = pending.paths.get(&root.id);
            if paths.is_none() && !pending.everything {
                return false;
            }
            let was_offline = offline.contains(&root.id);
            if !root.path.is_dir() {
                return !was_offline;
            }
            let request = ScanRequest {
                kind: library.kind,
                root,
                known: &known,
                folders: &[],
                bad_words: &self.settings.bad_words,
                skipped_folders: &self.settings.skipped_folders,
                only: None,
            };
            let has_changes = |paths| {
                let inside = unassigned.iter().filter_map(|video| video.strip_prefix(&root.path).ok());
                let unassigned: Vec<PathBuf> = inside.map(PathBuf::from).collect();
                mm_scan::has_changes(&request, &unassigned, paths, &self.core.events.watch().is_stopped)
            };
            was_offline || pending.everything || paths.is_some_and(has_changes)
        }))
    }
}

#[cfg(test)]
mod tests;
