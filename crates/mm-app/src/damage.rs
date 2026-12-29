//! Videos that may be damaged: what the library knows about them, and the check whether their end is missing.
//!
//! Whether a video is much shorter than its runtime is not stored: it is asked for each time, so it is right as soon as a
//! title is matched or edited, and nothing has to be read again for it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use mm_domain::files::{FileProblem, FileRole, KnownFile};
use mm_domain::ids::{ItemRef, JobId, LibraryId, MediaFileId, RootId, ShowId, Timestamp};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::library::LibraryKind;
use mm_naming::piece_of;
use mm_probe::{Ending, ProbeError, ending};
use mm_scan::modified_of;
use mm_store::{Runtime, Suspect};

use crate::app::Core;
use crate::bulk::{is_note, markers_of};
use crate::items::{Scope, targets};
use crate::jobs::{JobContext, Stop};
use crate::subtitles::videos_of;
use crate::{App, Reply};

/// Types that every `ffprobe` can read, so an error is about the file. A disc image, a link or a rare type is not one.
const READABLE: [&str; 26] = [
    "3gp", "asf", "avi", "divx", "evo", "flv", "m2ts", "m2v", "m4v", "mk3d", "mkv", "mov", "mp4", "mpeg", "mpg",
    "mt2s", "mts", "ogm", "qt", "rm", "rmvb", "ts", "vob", "webm", "wmv", "xvid",
];
/// In these, `ffprobe` takes the length from the first and the last time stamp, and those of joined recordings start again.
/// shortcut: a transport stream named `.mp4` counts as MP4, until `MediaInfo::container` holds the format that was found.
const UNRELIABLE_LENGTH: [&str; 9] = ["evo", "m2ts", "m2v", "mpeg", "mpg", "mt2s", "mts", "ts", "vob"];
/// Enough to see that a drive still gives what is in a file.
const SAMPLE: u64 = 64 * 1024;

/// A network drive that wakes up its disks can stand still for a while.
const PATIENCE: Duration = Duration::from_mins(1);
/// How long a cancelled check waits on.
const CANCEL_INTERVAL: Duration = Duration::from_millis(100);
/// After as many videos of a folder in a row without an answer, its drive does not answer at all.
const STUCK: usize = 3;

impl App {
    /// The videos of a movie, or of the show that a show, season or episode belongs to, that may be damaged.
    pub fn video_problems(&self, item: ItemRef) -> Reply<HashMap<MediaFileId, FileProblem>> {
        self.run(move |core| {
            let suspects = match item {
                ItemRef::Movie(id) => core.store.suspicious_movies(None, Some(id))?,
                _ => match core.store.show_of(item)? {
                    Some(show) => {
                        let suspects = core.store.suspicious_episodes(None, Some(show))?;
                        suspects.into_iter().map(|(_, suspect)| suspect).collect()
                    }
                    None => Vec::new(),
                },
            };
            Ok(suspects.iter().filter_map(|suspect| Some((suspect.file, problem_of(suspect)?))).collect())
        })
    }

    /// Looks whether the end of videos is missing: of these items, or of the whole library. Only MKV and MP4 files and
    /// their relatives say how long they should be; the other types are listed as not checked.
    ///
    /// It reads 64 to 1,040 bytes of each video, at the start and, in an MP4 file, at the start of each of its parts (see
    /// `mm_probe::ending`), one video after the other. Nothing is tried again: a drive that does not answer says
    /// nothing about a video.
    pub fn start_video_check(&self, library: LibraryId, items: Option<Vec<ItemRef>>) -> JobId {
        let core = Arc::clone(&self.core);
        self.core.jobs.start(JobKind::Check, Some(library), move |job| check(&core, library, items, PATIENCE, job))
    }
}

/// Movies with a video that may be damaged.
pub(crate) fn damaged_movies(core: &Core, library: Option<LibraryId>) -> mm_store::Result<HashSet<ItemRef>> {
    let suspects = core.store.suspicious_movies(library, None)?;
    Ok(suspects.iter().filter(|suspect| problem_of(suspect).is_some()).map(|suspect| suspect.item).collect())
}

/// The same for episodes, each with its show.
pub(crate) fn damaged_episodes(
    core: &Core,
    library: Option<LibraryId>,
    show: Option<ShowId>,
) -> mm_store::Result<Vec<(ShowId, ItemRef)>> {
    let mut suspects = core.store.suspicious_episodes(library, show)?;
    suspects.retain(|(_, suspect)| problem_of(suspect).is_some());
    Ok(suspects.into_iter().map(|(show, suspect)| (show, suspect.item)).collect())
}

/// The worst that is certain. Discs are left out: their many files say little alone.
fn problem_of(suspect: &Suspect) -> Option<FileProblem> {
    if piece_of(&suspect.path).is_some() || is_note(&suspect.path) {
        return None;
    }
    if suspect.size == 0 {
        return Some(FileProblem::Empty);
    }
    if !is_one_of(&suspect.path, &READABLE) {
        return None;
    }
    let is_short =
        || suspect.runtime == Runtime::Short && !is_one_of(&suspect.path, &UNRELIABLE_LENGTH) && is_whole_film(suspect);
    suspect
        .stored
        .or_else(|| suspect.has_no_video.then_some(FileProblem::NoVideo))
        .or_else(|| is_short().then_some(FileProblem::Short))
}

/// Whether the runtime of the title is that of this video: it is not a part whose number the library does not know, and
/// not another cut. "Part 1" can be the title, but nobody can tell.
fn is_whole_film(suspect: &Suspect) -> bool {
    let kind = if matches!(suspect.item, ItemRef::Movie(_)) { LibraryKind::Movies } else { LibraryKind::Tv };
    let is_resolution = |word: &str| word == "SD" || word.trim_end_matches('p').parse::<u16>().is_ok();
    let has_plain_version = suspect.version.as_ref().is_none_or(|version| version.split(' ').all(is_resolution));
    has_plain_version && markers_of(&suspect.path, kind).is_empty()
}

fn is_one_of(path: &Path, extensions: &[&str]) -> bool {
    path.extension().is_some_and(|extension| extensions.iter().any(|known| extension.eq_ignore_ascii_case(known)))
}

/// Remembers that `ffprobe` found nothing in a video, when the drive still gives the file as the library knows it.
pub(crate) fn note_unreadable(core: &Core, file: MediaFileId, path: &Path) -> mm_store::Result<()> {
    match read_ends(path) {
        Ok(found) => core.store.set_video_problem(file, found, Some(FileProblem::Unreadable)).map(drop),
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "the drive does not give the file");
            Ok(())
        }
    }
}

/// Reads the first and the last bytes. Gives size and time.
fn read_ends(path: &Path) -> io::Result<(u64, Timestamp)> {
    let mut file = File::open(path)?;
    let found = file.metadata()?;
    let mut sample = vec![0; usize::try_from(found.len().min(SAMPLE)).unwrap_or_default()];
    file.read_exact(&mut sample)?;
    file.seek(SeekFrom::Start(found.len() - sample.len() as u64))?;
    file.read_exact(&mut sample)?;
    Ok((found.len(), modified_of(&found)))
}

fn check(
    core: &Core,
    library: LibraryId,
    items: Option<Vec<ItemRef>>,
    patience: Duration,
    job: &JobContext,
) -> Result<(), Stop> {
    let scope = Scope::load(&core.store, library)?;
    let offline = core.store.offline_roots()?;
    let mut videos = core.store.known_files(library)?;
    videos.retain(|file| {
        // What is empty is known, and the others only say where a film is.
        let has_content = file.size > 0 && !is_note(&file.path);
        file.role == FileRole::Video && !file.missing && has_content && !offline.contains(&file.root_id)
    });
    if let Some(items) = items {
        let mut wanted = HashSet::new();
        for target in targets(&core.store, &items)? {
            wanted.extend(videos_of(core, &target)?.into_iter().map(|(_, file, _)| file));
        }
        videos.retain(|file| wanted.contains(&file.id));
    }
    job.set_progress(0, u32::try_from(videos.len()).ok(), String::new);
    let mut unknown: BTreeMap<String, usize> = BTreeMap::new();
    let roots: HashSet<RootId> = videos.iter().map(|video| video.root_id).collect();
    let mut lost: HashSet<RootId> = HashSet::new();
    let mut stuck: HashMap<RootId, usize> = HashMap::new();
    for video in &videos {
        job.check()?;
        let name = name_of(&video.path);
        if lost.contains(&video.root_id) {
            job.advance(|| name);
            continue;
        }
        let Some(root) = scope.library.roots.iter().find(|root| root.id == video.root_id) else { continue };
        let report = |code| job.report(ItemError { item: video.owners.first().copied(), label: name.clone(), code });
        let result = if piece_of(&video.path).is_some() {
            Ok(Ending::Unknown)
        } else {
            judge(core, library, video, patience, job)?
        };
        let stuck = stuck.entry(root.id).or_default();
        *stuck = if result == Err(ErrorCode::TimedOut) { *stuck + 1 } else { 0 };
        match result {
            Ok(Ending::Whole) => {}
            Ok(Ending::Cut) => report(ErrorCode::EndsEarly),
            Ok(Ending::Unknown) => *unknown.entry(type_of(&video.path)).or_default() += 1,
            // Not one message for every video of a drive that is gone.
            Err(cause) if *stuck == STUCK || cause == ErrorCode::NotFound && !root.path.is_dir() => {
                lost.insert(root.id);
                let folder = root.path.display().to_string();
                if lost == roots {
                    return Err(Stop::failed(folder, cause));
                }
                job.report(ItemError { item: None, label: folder, code: cause });
            }
            Err(cause) => report(cause),
        }
        job.advance(|| name.clone());
    }
    for (name, count) in unknown {
        job.report(ItemError { item: None, label: format!("{name} ({count})"), code: ErrorCode::CannotCheck });
    }
    Ok(())
}

/// The inner result is about this video.
fn judge(
    core: &Core,
    library: LibraryId,
    video: &KnownFile,
    patience: Duration,
    job: &JobContext,
) -> Result<Result<Ending, ErrorCode>, Stop> {
    // Asked for now, because it can have another name since the job began.
    let Some(path) = core.store.file_path(video.id)? else { return Ok(Err(ErrorCode::NotFound)) };
    let (ending, found) = match look(path, patience, job)? {
        Ok(found) => found,
        Err(cause) => return Ok(Err(cause)),
    };
    // Somebody may be copying it right now.
    if found != (video.size, video.modified) {
        return Ok(Err(ErrorCode::Changed));
    }
    let has_changed = match ending {
        Ending::Whole => core.store.set_video_problem(video.id, found, None)?,
        Ending::Cut => core.store.set_video_problem(video.id, found, Some(FileProblem::EndsEarly))?,
        Ending::Unknown => false,
    };
    if has_changed {
        job.items_changed(library);
    }
    Ok(Ok(ending))
}

type Found = (Ending, (u64, Timestamp));

/// Reads on a thread of its own: a drive that does not answer holds it, and nothing can end that.
fn look(path: PathBuf, patience: Duration, job: &JobContext) -> Result<Result<Found, ErrorCode>, Stop> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let read = || Ok((ending(&path)?, fs::metadata(&path)?));
        let found = read().map(|(ending, found)| (ending, (found.len(), modified_of(&found))));
        // Nobody waits after a cancel.
        let _ = sender.send(found.map_err(|error: io::Error| ProbeError::from(error).code()));
    });
    let end = Instant::now() + patience;
    loop {
        match receiver.recv_timeout(CANCEL_INTERVAL) {
            Ok(found) => return Ok(found),
            Err(RecvTimeoutError::Disconnected) => return Ok(Err(ErrorCode::Internal)),
            Err(RecvTimeoutError::Timeout) if Instant::now() >= end => return Ok(Err(ErrorCode::TimedOut)),
            Err(RecvTimeoutError::Timeout) => job.check()?,
        }
    }
}

/// "TS", or "`VIDEO_TS`" for a disc.
fn type_of(path: &Path) -> String {
    path.extension().map_or_else(|| name_of(path), |extension| extension.to_string_lossy().to_uppercase())
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

#[cfg(unix)]
#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::sync::Mutex;

    use mm_domain::jobs::JobState;
    use mm_domain::library::{Library, LibraryRoot};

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

    #[test]
    fn a_drive_that_stands_still_holds_neither_the_check_nor_a_cancel() {
        let temp = tempfile::tempdir().unwrap();
        // Opening it waits for somebody who writes.
        let pipe = temp.path().join("film.mkv");
        assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        let (app, _events) =
            App::open_with_secrets(&temp.path().join("data"), &temp.path().join("config"), Box::new(NoSecrets))
                .unwrap();
        let start = |patience| {
            let (pipe, answer) = (pipe.clone(), Arc::new(Mutex::new(None)));
            let result = Arc::clone(&answer);
            let id = app.core.jobs.start(JobKind::Check, None, move |job| {
                *result.lock().unwrap() = Some(look(pipe, patience, job)?);
                Ok(())
            });
            (id, answer)
        };
        let end_of = |id| loop {
            let state = app.jobs().into_iter().find(|job| job.progress.id == id).unwrap().progress.state;
            if !matches!(state, JobState::Queued | JobState::Running) {
                return state;
            }
            thread::sleep(Duration::from_millis(5));
        };
        let (id, answer) = start(Duration::from_millis(150));
        assert_eq!((end_of(id), *answer.lock().unwrap()), (JobState::Done, Some(Err(ErrorCode::TimedOut))));

        let begin = Instant::now();
        let (id, answer) = start(PATIENCE);
        while app.jobs().iter().any(|job| job.progress.id == id && job.progress.state == JobState::Queued) {
            thread::sleep(Duration::from_millis(5));
        }
        app.cancel_job(id);
        assert_eq!((end_of(id), *answer.lock().unwrap()), (JobState::Cancelled, None));
        assert!(begin.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_folder_that_stands_still_does_not_hold_up_the_others() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().canonicalize().unwrap();
        // Of the files, which come first, as many as it takes to give up, and one more.
        let stuck: Vec<PathBuf> = (0..=STUCK).map(|number| folder.join(format!("Stuck/{number}.mkv"))).collect();
        for path in stuck.iter().chain([&folder.join("Fine/fine.mkv")]) {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, [0x1A, 0x45, 0xDF, 0xA3, 0x80, 0x18, 0x53, 0x80, 0x67, 0x17, 0xFF, 0xFF, 0xFF]).unwrap();
        }
        let (app, _events) =
            App::open_with_secrets(&folder.join("data"), &folder.join("config"), Box::new(NoSecrets)).unwrap();
        let store = &app.core.store;
        let mut settings = store.settings().unwrap();
        settings.scan.ffprobe_path = Some(folder.join("none"));
        store.save_settings(&settings).unwrap();
        let roots = ["Stuck", "Fine"].map(|name| LibraryRoot { id: RootId::NEW, path: folder.join(name) });
        let library = Library {
            id: LibraryId::NEW,
            name: "Films".to_owned(),
            kind: LibraryKind::Movies,
            color: String::new(),
            icon: String::new(),
            roots: roots.into(),
            metadata_language: "de".to_owned(),
            set_info_folder: None,
            profile: None,
            rename_profile: None,
        };
        let library = store.save_library(&library).unwrap();
        let finish = || {
            while app.jobs().iter().any(|job| matches!(job.progress.state, JobState::Queued | JobState::Running)) {
                thread::sleep(Duration::from_millis(5));
            }
        };
        app.start_scan(library);
        finish();
        for path in &stuck {
            fs::remove_file(path).unwrap();
            assert!(Command::new("mkfifo").arg(path).status().unwrap().success());
        }
        let core = Arc::clone(&app.core);
        let patience = Duration::from_millis(150);
        let id =
            app.core.jobs.start(JobKind::Check, Some(library), move |job| check(&core, library, None, patience, job));
        finish();
        let status = app.jobs().into_iter().find(|job| job.progress.id == id).unwrap().progress;
        assert_eq!((status.state, Some(status.done)), (JobState::Done, status.total));
        let errors: Vec<_> = app.job_errors(id).into_iter().map(|error| (error.label, error.code)).collect();
        let late = |label: &str| (label.to_owned(), ErrorCode::TimedOut);
        let root = folder.join("Stuck").display().to_string();
        assert_eq!(errors, [late("0.mkv"), late("1.mkv"), late(&root), ("fine.mkv".to_owned(), ErrorCode::EndsEarly)]);
    }
}
