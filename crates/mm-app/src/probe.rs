//! Reads the technical data of new videos.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use mm_domain::ids::{JobId, LibraryId, MediaFileId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_probe::{Ffprobe, ProbeError};
use rayon::prelude::*;

use crate::App;
use crate::app::Core;
use crate::damage;
use crate::jobs::{JobContext, Stop};

/// More would only make a hard disk seek.
const THREADS: usize = 4;
/// For the second try. A network drive that wakes up its disks can stand still for longer than the first one waits.
const PATIENCE: Duration = Duration::from_mins(2);
/// After as many second tries in a row that took too long, the drive does not answer at all.
const STUCK: usize = 3;

impl App {
    /// Reads the technical data of the videos that have none. A scan starts this job by itself. It fails with
    /// [`ErrorCode::ToolMissing`] when there is no `ffprobe`.
    pub fn start_probe(&self, library: LibraryId) -> JobId {
        start(&self.core, library, false)
    }
}

pub(crate) fn start(core: &Arc<Core>, library: LibraryId, is_quiet: bool) -> JobId {
    let shared = Arc::clone(core);
    core.jobs.start_once(JobKind::Probe, library, is_quiet, move |job| run(&shared, library, job))
}

fn run(core: &Core, library: LibraryId, job: &JobContext) -> Result<(), Stop> {
    let videos = core.store.unprobed_videos(library)?;
    if videos.is_empty() {
        return Ok(());
    }
    let settings = core.settings()?;
    let ffprobe = Ffprobe::locate(settings.scan.ffprobe_path.as_deref())
        .map_err(|error| Stop::failed("ffprobe", error.code()))?;
    let patient = ffprobe.clone().with_timeout(PATIENCE);
    read_all(core, [&ffprobe, &patient], library, &videos, job)
}

/// Videos that take too long get a second try when all others are done.
fn read_all(
    core: &Core,
    [ffprobe, patient]: [&Ffprobe; 2],
    library: LibraryId,
    videos: &[(MediaFileId, PathBuf)],
    job: &JobContext,
) -> Result<(), Stop> {
    job.set_progress(0, u32::try_from(videos.len()).ok(), || name_of(&videos[0].1));
    let pool = rayon::ThreadPoolBuilder::new().num_threads(THREADS).build().map_err(|error| {
        tracing::error!(%error, "no threads for ffprobe");
        Stop::failed("", ErrorCode::Internal)
    })?;
    let late = Mutex::new(Vec::new());
    pool.install(|| {
        videos.par_iter().try_for_each(|(file, path)| -> Result<(), Stop> {
            job.check()?;
            let label = name_of(path);
            if let Some(Speed::TooSlow) = job.guard(&label, || probe(core, ffprobe, *file, path, job)).transpose()? {
                late.lock().unwrap_or_else(PoisonError::into_inner).push((*file, path));
                return Ok(());
            }
            job.items_changed(library);
            job.advance(|| label);
            Ok(())
        })
    })?;
    let mut stuck = 0;
    for (file, path) in late.into_inner().unwrap_or_else(PoisonError::into_inner) {
        job.check()?;
        let label = name_of(path);
        let speed = if stuck < STUCK {
            job.guard(&label, || probe(core, patient, file, path, job)).transpose()?
        } else {
            Some(Speed::TooSlow)
        };
        if let Some(Speed::TooSlow) = speed {
            stuck += 1;
            tracing::warn!(path = %path.display(), "cannot be probed: the drive does not answer");
            job.report(ItemError { item: None, label: label.clone(), code: ErrorCode::TimedOut });
        } else {
            stuck = 0;
        }
        job.items_changed(library);
        job.advance(|| label);
    }
    Ok(())
}

enum Speed {
    /// Also when the file cannot be read, which is reported.
    Done,
    TooSlow,
}

fn probe(core: &Core, ffprobe: &Ffprobe, file: MediaFileId, path: &Path, job: &JobContext) -> Result<Speed, Stop> {
    let mut path = path.to_owned();
    let mut result = ffprobe.probe(&path, job.cancel_flag());
    if matches!(&result, Err(error) if error.code() == ErrorCode::NotFound) {
        // Renamed since the job began?
        let moved: Option<PathBuf> = core.store.file_path(file)?.filter(|now| *now != path);
        if let Some(moved) = moved {
            path = moved;
            result = ffprobe.probe(&path, job.cancel_flag());
        }
    }
    match result {
        Ok(info) => core.store.save_media_infos(&[(file, info)])?,
        Err(ProbeError::Cancelled) => return Err(Stop::Cancelled),
        Err(ProbeError::Timeout) => return Ok(Speed::TooSlow),
        Err(error) if error.code() == ErrorCode::ToolMissing => return Err(Stop::failed("ffprobe", error.code())),
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "cannot be probed");
            if matches!(error, ProbeError::Damaged) {
                damage::note_unreadable(core, file, &path)?;
            }
            job.report(ItemError { item: None, label: name_of(&path), code: error.code() });
        }
    }
    Ok(Speed::Done)
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

#[cfg(unix)]
#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;

    use mm_domain::ids::RootId;
    use mm_domain::jobs::JobState;
    use mm_domain::library::{Library, LibraryKind, LibraryRoot};

    use super::*;
    use crate::settings::{KeychainError, SecretStore};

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

    /// Probes these videos with a program that hangs at `asleep` once and at `dead` always.
    fn errors(names: &[&str], [first, second]: [Duration; 2]) -> Vec<(String, ErrorCode)> {
        let temp = tempfile::tempdir().unwrap();
        let program = temp.path().join("ffprobe");
        let script = "#!/bin/sh
for file; do :; done
case \"$file\" in
*dead*) exec sleep 60;;
*asleep*) test -e \"${file#file:}.awake\" || { touch \"${file#file:}.awake\"; exec sleep 60; };;
esac
echo '{\"streams\":[],\"format\":{}}'
";
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let videos = names.iter().zip(1..).map(|(name, id)| {
            let path = temp.path().join(name);
            fs::write(&path, "").unwrap();
            (MediaFileId(id), path)
        });
        let videos: Vec<_> = videos.collect();
        let (app, _events) =
            App::open_with_secrets(&temp.path().join("data"), &temp.path().join("config"), Box::new(NoSecrets))
                .unwrap();
        let core = Arc::clone(&app.core);
        let id = app.core.jobs.start(JobKind::Probe, None, move |job| {
            let ffprobe = Ffprobe::locate(Some(&program)).map_err(|error| Stop::failed("", error.code()))?;
            let tries = [&ffprobe.clone().with_timeout(first), &ffprobe.with_timeout(second)];
            read_all(&core, tries, LibraryId(1), &videos, job)
        });
        let progress = || app.jobs().into_iter().find(|job| job.progress.id == id).unwrap().progress;
        while matches!(progress().state, JobState::Queued | JobState::Running) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!((progress().state, progress().done as usize), (JobState::Done, names.len()));
        app.job_errors(id).into_iter().map(|error| (error.label, error.code)).collect()
    }

    #[test]
    fn a_video_on_a_sleeping_drive_gets_a_second_try() {
        assert_eq!(errors(&["a.mkv", "asleep.mkv"], [Duration::from_secs(1), Duration::from_secs(30)]), []);
    }

    #[test]
    fn a_drive_that_does_not_answer_does_not_hold_up_the_job_for_every_video() {
        let names = ["dead1", "dead2", "dead3", "dead4", "dead5"];
        let mut errors = errors(&names, [Duration::from_millis(10); 2]);
        errors.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(errors, names.map(|name| (name.to_owned(), ErrorCode::TimedOut)));
    }

    #[test]
    fn a_video_that_was_not_read_in_time_is_not_called_damaged() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().canonicalize().unwrap();
        let program = folder.join("ffprobe");
        fs::write(&program, "#!/bin/sh\nexec sleep 60\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        fs::create_dir(folder.join("Films")).unwrap();
        fs::write(folder.join("Films/heat.mkv"), "x").unwrap();
        let (app, _events) =
            App::open_with_secrets(&folder.join("data"), &folder.join("config"), Box::new(NoSecrets)).unwrap();
        let store = &app.core.store;
        let library = Library {
            id: LibraryId::NEW,
            name: "Films".to_owned(),
            kind: LibraryKind::Movies,
            color: String::new(),
            icon: String::new(),
            roots: vec![LibraryRoot { id: RootId::NEW, path: folder.join("Films") }],
            metadata_language: "de".to_owned(),
            set_info_folder: None,
            profile: None,
            rename_profile: None,
        };
        let library = store.save_library(&library).unwrap();
        let mut settings = store.settings().unwrap();
        settings.scan.ffprobe_path = Some(folder.join("none"));
        store.save_settings(&settings).unwrap();
        app.start_scan(library);
        let wait = || {
            while app.jobs().iter().any(|job| matches!(job.progress.state, JobState::Queued | JobState::Running)) {
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        wait();
        let core = Arc::clone(&app.core);
        let id = app.core.jobs.start(JobKind::Probe, None, move |job| {
            let ffprobe = Ffprobe::locate(Some(&program)).map_err(|error| Stop::failed("", error.code()))?;
            let hasty = ffprobe.with_timeout(Duration::from_millis(10));
            read_all(&core, [&hasty, &hasty], library, &core.store.unprobed_videos(library)?, job)
        });
        wait();
        assert_eq!(app.job_errors(id)[0].code, ErrorCode::TimedOut);
        assert_eq!(store.suspicious_movies(None, None).unwrap(), []);
        assert_eq!(store.unprobed_videos(library).unwrap().len(), 1, "the next scan tries again");
    }
}
