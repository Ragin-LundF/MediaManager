//! Reports and time are made up here; `tests/watching.rs` has the real ones.

use std::fs;
use std::path::Path;

use mm_domain::ids::{ItemRef, RootId};
use mm_domain::library::{LibraryKind, LibraryRoot};
use mm_domain::settings::ScanInterval;
use notify::event::{CreateKind, RemoveKind};
use notify::{Event, EventKind};
use tempfile::TempDir;

use super::*;
use crate::settings::KeychainError;
use crate::{Files, Reply, SecretStore};

const CLOCK: Timestamp = Timestamp(1_800_000_000);

struct NoSecrets;

impl SecretStore for NoSecrets {
    fn get(&self, _: &str) -> Result<Option<String>, KeychainError> {
        Ok(None)
    }

    fn set(&self, _: &str, _: &str) -> Result<(), KeychainError> {
        Err(KeychainError)
    }

    fn remove(&self, _: &str) -> Result<(), KeychainError> {
        Err(KeychainError)
    }
}

struct Fixture {
    watcher: Watcher,
    signals: Receiver<Signal>,
    now: Instant,
    app: App,
    temp: TempDir,
}

fn wait<T>(reply: Reply<T>) -> T {
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(reply).unwrap()
}

/// With a library `Movies` that has been scanned.
fn fixture() -> (Fixture, LibraryId) {
    let temp = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    let (app, _) =
        App::open_with_secrets(&temp.path().join("data"), &temp.path().join("config"), Box::new(NoSecrets)).unwrap();
    let (sender, signals) = mpsc::channel();
    app.core.events.watch().signals.set(sender).unwrap();
    // The reports of the system go nowhere.
    let watcher = Watcher::new(Arc::clone(&app.core), mpsc::channel().0, HashMap::new(), Patience::default());
    let mut fixture = Fixture { watcher, signals, now: Instant::now(), app, temp };
    fixture.change_settings(|scan| scan.ffprobe_path = Some("/no/ffprobe".into()));
    fixture.write("Movies/Heat (1995)/Heat.mkv");
    let library = fixture.add_library("Movies");
    (fixture, library)
}

impl Fixture {
    fn write(&self, path: &str) {
        let path = self.temp.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "video").unwrap();
    }

    fn add_library(&mut self, name: &str) -> LibraryId {
        let path = self.temp.path().join(name);
        fs::create_dir_all(&path).unwrap();
        let library = Library {
            id: LibraryId::NEW,
            name: name.to_owned(),
            kind: LibraryKind::Movies,
            color: String::new(),
            icon: String::new(),
            roots: vec![LibraryRoot { id: RootId::NEW, path }],
            metadata_language: "en".to_owned(),
            set_info_folder: None,
            profile: None,
            rename_profile: None,
        };
        let id = wait(self.app.save_library(library));
        self.app.start_scan(id);
        assert_eq!(self.work_after(0), None);
        id
    }

    fn change_settings(&self, change: impl FnOnce(&mut ScanSettings)) {
        let mut settings = wait(self.app.settings());
        change(&mut settings.scan);
        wait(self.app.save_settings(settings));
    }

    fn report(&mut self, kind: EventKind, path: &str) {
        let event = Event::new(kind).add_path(self.temp.path().join(path));
        self.watcher.take(Signal::Files(Ok(event)), self.now, CLOCK);
    }

    /// Like [`Self::work_after`], but the user cancels the scan.
    fn cancel_after(&mut self, seconds: u64) {
        // Two scans run at once, so this one waits.
        let others = [LibraryId(98), LibraryId(99)].map(|library| {
            let (end, is_ended) = mpsc::channel::<()>();
            self.app.core.jobs.start(JobKind::Scan, Some(library), move |_| {
                let _ = is_ended.recv();
                Ok(())
            });
            end
        });
        self.now += Duration::from_secs(seconds);
        self.take_signals();
        self.watcher.work(self.now, CLOCK);
        let waiting = self.app.jobs().into_iter().find(|job| job.progress.state == JobState::Queued).unwrap();
        self.app.cancel_job(waiting.progress.id);
        drop(others);
        self.wait_for_jobs();
        self.take_signals();
    }

    /// Lets time pass, and gives what the watcher does then. Waits for scans it starts.
    fn work_after(&mut self, seconds: u64) -> Option<Duration> {
        self.now += Duration::from_secs(seconds);
        self.wait_for_jobs();
        self.take_signals();
        let pause = self.watcher.work(self.now, CLOCK);
        self.wait_for_jobs();
        self.take_signals();
        pause
    }

    fn take_signals(&mut self) {
        while let Ok(signal) = self.signals.try_recv() {
            self.watcher.take(signal, self.now, CLOCK);
        }
    }

    fn wait_for_jobs(&self) {
        while self.app.jobs().iter().any(|job| {
            job.progress.kind != JobKind::Nfo && matches!(job.progress.state, JobState::Queued | JobState::Running)
        }) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Scans that nobody asked for.
    fn scans(&self, library: LibraryId) -> usize {
        let is_meant = |job: &&crate::JobStatus| job.library == Some(library) && job.progress.kind == JobKind::Scan;
        self.app.jobs().iter().filter(is_meant).filter(|job| job.is_quiet).count()
    }

    fn titles(&self, library: LibraryId) -> usize {
        wait(self.app.movies(Some(library))).len()
    }
}

fn new_file() -> EventKind {
    EventKind::Create(CreateKind::File)
}

#[test]
fn many_changes_give_one_scan_once_they_are_over() {
    let (mut fixture, movies) = fixture();
    for file in ["Up (2009)/Up.mkv", "Up (2009)/Up.nfo", "Alien (1979)/Alien.mkv"] {
        fixture.write(&format!("Movies/{file}"));
        fixture.report(new_file(), &format!("Movies/{file}"));
        assert_eq!(fixture.work_after(8), Some(Duration::from_secs(2)));
    }
    assert_eq!(fixture.scans(movies), 0);
    assert_eq!(fixture.work_after(2), None);
    assert_eq!((fixture.scans(movies), fixture.titles(movies)), (1, 3));
    assert_eq!(fixture.work_after(600), None);
    assert_eq!(fixture.scans(movies), 1);
}

#[test]
fn a_scan_waits_for_whoever_writes_in_the_library() {
    let (mut fixture, movies) = fixture();
    let (end, is_ended) = mpsc::channel::<()>();
    let writer = move |_: &crate::jobs::JobContext| {
        let _ = is_ended.recv();
        Ok(())
    };
    fixture.app.core.jobs.start(JobKind::Nfo, Some(movies), writer);
    fixture.write("Movies/Up (2009)/Up.mkv");
    fixture.report(new_file(), "Movies/Up (2009)/Up.mkv");
    assert_eq!(fixture.work_after(600), None, "sleeps until the job ends");
    assert_eq!(fixture.scans(movies), 0);

    drop(end);
    let signal = fixture.signals.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(matches!(signal, Signal::JobEnded(job) if job.progress.kind == JobKind::Nfo));
    fixture.work_after(0);
    assert_eq!((fixture.scans(movies), fixture.titles(movies)), (1, 2));
}

#[test]
fn what_the_app_wrote_itself_needs_no_scan() {
    let (mut fixture, movies) = fixture();
    let item = ItemRef::Movie(wait(fixture.app.movies(Some(movies)))[0].id);
    let job = fixture.app.start_nfo_write(movies, vec![item], false, Files::Write);
    while fixture.app.jobs().iter().any(|status| status.progress.id == job && status.progress.state != JobState::Done) {
        std::thread::sleep(Duration::from_millis(1));
    }
    let folder = fixture.temp.path().join("Movies/Heat (1995)");
    let nfo = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let nfo = nfo.into_iter().find(|name| Path::new(name).extension().is_some_and(|end| end == "nfo")).unwrap();
    let nfo = format!("Movies/Heat (1995)/{nfo}");
    fixture.report(new_file(), &nfo);
    assert_eq!(fixture.work_after(10), None);
    assert_eq!(fixture.scans(movies), 0);

    // Somebody else changes the same file.
    fs::write(fixture.temp.path().join(&nfo), "<movie><title>Heat</title></movie>").unwrap();
    fixture.report(new_file(), &nfo);
    fixture.work_after(10);
    assert_eq!(fixture.scans(movies), 1);
}

#[test]
fn noise_does_not_even_wake_the_watcher() {
    let (mut fixture, movies) = fixture();
    for file in [".DS_Store", "Heat (1995)/.mm-write-a1b2c3.tmp", "@eaDir/Heat.mkv", "Heat (1995)/._Heat.mkv"] {
        fixture.write(&format!("Movies/{file}"));
        fixture.report(new_file(), &format!("Movies/{file}"));
    }
    fixture.report(EventKind::Create(CreateKind::Folder), "Movies");
    fixture.report(new_file(), "Elsewhere/Up.mkv");
    assert_eq!(fixture.work_after(5), None);
    assert_eq!(fixture.scans(movies), 0);
}

#[test]
fn watches_follow_libraries_and_settings() {
    let (mut fixture, movies) = fixture();
    let kids = fixture.add_library("Kids");
    let folder = |name: &str| fixture.temp.path().join(name);
    let (movies_folder, kids_folder) = (folder("Movies"), folder("Kids"));
    let both = HashSet::from([movies_folder, kids_folder.clone()]);
    assert_eq!(fixture.watcher.folders.watched(), &both);

    fixture.write("Movies/Up (2009)/Up.mkv");
    fixture.report(new_file(), "Movies/Up (2009)/Up.mkv");
    wait(fixture.app.remove_library(movies));
    assert_eq!(fixture.work_after(10), None);
    assert_eq!(fixture.scans(movies), 0);
    assert_eq!(fixture.watcher.folders.watched(), &HashSet::from([kids_folder]));

    fixture.change_settings(|scan| scan.watch_folders = false);
    fixture.work_after(0);
    assert_eq!(fixture.watcher.folders.watched(), &HashSet::new());
    fixture.change_settings(|scan| scan.watch_folders = true);
    fixture.work_after(0);
    assert_eq!(fixture.watcher.folders.watched().len(), 1);
    assert_eq!(fixture.scans(kids), 0);
}

#[test]
fn a_folder_that_goes_away_is_no_problem_and_is_watched_again_later() {
    let (mut fixture, movies) = fixture();
    let (folder, away) = (fixture.temp.path().join("Movies"), fixture.temp.path().join("away"));
    fs::rename(&folder, &away).unwrap();
    fixture.report(EventKind::Remove(RemoveKind::Any), "Movies");
    fixture.work_after(10);
    assert_eq!(fixture.scans(movies), 1);
    assert_eq!(wait(fixture.app.offline_roots()).len(), 1);
    let job = fixture.app.jobs().into_iter().find(|job| job.is_quiet).unwrap();
    assert_eq!((job.progress.state, job.progress.error_count), (JobState::Done, 0));

    fixture.report(EventKind::Remove(RemoveKind::Any), "Movies");
    fixture.work_after(10);
    assert_eq!(fixture.scans(movies), 1, "known already");

    assert_eq!(fixture.work_after(60), Some(CLOCK_CHECK), "looks whether it is back");
    assert_eq!(fixture.scans(movies), 1);

    fs::rename(&away, &folder).unwrap();
    fixture.work_after(60);
    assert_eq!(fixture.scans(movies), 2, "nobody reports that a drive is back");
    assert_eq!(fixture.work_after(0), None);
    assert!(fixture.watcher.folders.watched().contains(&folder));
    assert_eq!(wait(fixture.app.offline_roots()).len(), 0);
}

#[test]
fn libraries_are_scanned_when_the_interval_has_passed() {
    let (mut fixture, movies) = fixture();
    let kids = fixture.add_library("Kids");
    let hours_ago = |hours: i64| Timestamp(CLOCK.0 - hours * 3600);
    fixture.watcher.last_scans = HashMap::from([(movies, hours_ago(7)), (kids, hours_ago(5))]);
    assert_eq!(fixture.work_after(0), None, "off");

    fixture.change_settings(|scan| scan.interval = ScanInterval::SixHours);
    assert_eq!(fixture.work_after(0), Some(CLOCK_CHECK), "looks at the clock again soon, as timers sleep");
    assert_eq!((fixture.scans(movies), fixture.scans(kids)), (1, 0));
    fixture.work_after(0);
    assert_eq!((fixture.scans(movies), fixture.scans(kids)), (1, 0), "counts from the last scan");
}

#[test]
fn a_folder_that_is_back_but_unreadable_is_scanned_once() {
    let (mut fixture, movies) = fixture();
    let root = wait(fixture.app.libraries())[0].roots[0].id;
    fixture.watcher.offline = HashSet::from([root]);
    fixture.watcher.needs_refresh = false;
    for _ in 0..3 {
        // As if the scan had not reached it either.
        fixture.watcher.work(fixture.now, CLOCK);
        fixture.wait_for_jobs();
    }
    assert_eq!(fixture.scans(movies), 1);
}

#[test]
fn a_cancelled_scan_is_made_up_for_later_and_not_at_once() {
    let (mut fixture, movies) = fixture();
    fixture.write("Movies/Up (2009)/Up.mkv");
    fixture.report(new_file(), "Movies/Up (2009)/Up.mkv");
    fixture.cancel_after(10);
    assert_eq!(fixture.work_after(60), Some(Duration::from_mins(9)));
    fixture.report(new_file(), "Movies/Up (2009)/Up.mkv");
    fixture.work_after(60);
    assert_eq!((fixture.scans(movies), fixture.titles(movies)), (1, 1), "also not with the next change");

    fixture.work_after(PAUSE.as_secs());
    assert_eq!((fixture.scans(movies), fixture.titles(movies)), (2, 2));
    assert_eq!(fixture.work_after(600), None);
    assert_eq!(fixture.scans(movies), 2);
}

#[test]
fn a_scan_the_user_did_makes_up_for_a_cancelled_one() {
    let (mut fixture, movies) = fixture();
    fixture.write("Movies/Up (2009)/Up.mkv");
    fixture.report(new_file(), "Movies/Up (2009)/Up.mkv");
    fixture.cancel_after(10);
    fixture.app.start_scan(movies);
    assert_eq!(fixture.work_after(0), None);
    fixture.work_after(600);
    assert_eq!(fixture.scans(movies), 1);
}

#[test]
fn what_changes_during_a_scan_waits_for_the_next_one() {
    let (mut fixture, movies) = fixture();
    fixture.write("Movies/Up (2009)/Up.mkv");
    fixture.report(new_file(), "Movies/Up (2009)/Up.mkv");
    fixture.now += Duration::from_secs(10);
    fixture.watcher.work(fixture.now, CLOCK);
    // Reported before the watcher learns that the scan has ended.
    fixture.wait_for_jobs();
    fixture.write("Movies/Alien (1979)/Alien.mkv");
    fixture.report(new_file(), "Movies/Alien (1979)/Alien.mkv");
    fixture.work_after(10);
    assert_eq!((fixture.scans(movies), fixture.titles(movies)), (2, 3));
}

#[test]
fn a_cancelled_scan_does_not_count_for_the_interval() {
    let (mut fixture, movies) = fixture();
    let long_ago = Timestamp(CLOCK.0 - 7 * 3600);
    fixture.watcher.last_scans = HashMap::from([(movies, long_ago)]);
    fixture.change_settings(|scan| scan.interval = ScanInterval::SixHours);
    fixture.cancel_after(0);
    assert_eq!(fixture.watcher.last_scans[&movies], long_ago);
    fixture.work_after(60);
    assert_eq!(fixture.scans(movies), 1);
    fixture.work_after(PAUSE.as_secs());
    assert_eq!(fixture.scans(movies), 2);
}

#[test]
fn a_drive_that_is_back_is_tried_again_after_a_cancelled_scan() {
    let (mut fixture, movies) = fixture();
    let (folder, away) = (fixture.temp.path().join("Movies"), fixture.temp.path().join("away"));
    fs::rename(&folder, &away).unwrap();
    fixture.report(EventKind::Remove(RemoveKind::Any), "Movies");
    fixture.work_after(10);
    fs::rename(&away, &folder).unwrap();
    fixture.cancel_after(60);
    assert_eq!(wait(fixture.app.offline_roots()).len(), 1);
    fixture.work_after(PAUSE.as_secs());
    assert_eq!((fixture.scans(movies), wait(fixture.app.offline_roots()).len()), (3, 0));
}

#[test]
fn a_scan_the_user_asks_for_while_it_waits_tells_about_problems() {
    let (mut fixture, movies) = fixture();
    let folder = fixture.temp.path().join("Movies");
    fs::rename(&folder, fixture.temp.path().join("away")).unwrap();
    let scan = |fixture: &Fixture, is_loud: bool| {
        let writer = fixture.app.core.jobs.start(JobKind::Trash, Some(movies), |_| {
            std::thread::sleep(Duration::from_millis(50));
            Ok(())
        });
        let id = scan::start_quietly(&fixture.app.core, movies);
        assert!(writer != id && (!is_loud || fixture.app.start_scan(movies) == id));
        fixture.wait_for_jobs();
        fixture.app.job_errors(id).len()
    };
    assert_eq!((scan(&fixture, false), scan(&fixture, true)), (0, 1));
    fixture.take_signals();
}

#[test]
fn lost_reports_count_as_a_change_of_everything_but_do_not_scan_all_the_time() {
    let (mut fixture, movies) = fixture();
    let lose = |fixture: &mut Fixture| {
        fixture.watcher.take(Signal::Files(Err(notify::Error::generic("lost"))), fixture.now, CLOCK);
    };
    fixture.write("Movies/Up (2009)/Up.mkv");
    // For half an hour.
    for _ in 0..180 {
        lose(&mut fixture);
        fixture.work_after(10);
    }
    assert_eq!(fixture.titles(movies), 2);
    assert!((1..=3).contains(&fixture.scans(movies)), "{}", fixture.scans(movies));
}

#[test]
fn a_deleted_video_without_a_title_leaves_the_list() {
    let (mut fixture, _) = fixture();
    let series = Library { kind: LibraryKind::Tv, ..wait(fixture.app.libraries()).remove(0) };
    let path = fixture.temp.path().join("Series");
    fixture.write("Series/loose.mkv");
    fixture.write("Series/other.mkv");
    let roots = vec![LibraryRoot { id: RootId::NEW, path: path.clone() }];
    let series = wait(fixture.app.save_library(Library { id: LibraryId::NEW, roots, ..series }));
    fixture.app.start_scan(series);
    fixture.work_after(0);
    assert_eq!(wait(fixture.app.unassigned_videos(series)).len(), 2);
    fs::remove_file(path.join("loose.mkv")).unwrap();
    fixture.report(EventKind::Remove(RemoveKind::File), "Series/loose.mkv");
    fixture.work_after(10);
    assert_eq!(wait(fixture.app.unassigned_videos(series)), [path.join("other.mkv")]);
}

#[test]
fn a_scan_of_a_folder_is_no_scan_of_the_library() {
    let (mut fixture, movies) = fixture();
    let before = fixture.watcher.last_scans.clone();
    fixture.watcher.owed.insert(movies);
    let folder = crate::ScanFolder { path: fixture.temp.path().join("Movies/Heat (1995)"), is_loose: false };
    fixture.app.start_folder_scan(movies, vec![folder]);
    fixture.wait_for_jobs();
    while let Ok(signal) = fixture.signals.try_recv() {
        fixture.watcher.take(signal, fixture.now, Timestamp(CLOCK.0 + 60));
    }
    assert_eq!((&fixture.watcher.last_scans, fixture.watcher.owed.contains(&movies)), (&before, true));
}
