//! Drives that go away in the middle of a file.

#[path = "../../../mm-probe/tests/common/audio.rs"]
#[allow(dead_code, reason = "only MP3 files are needed")]
mod audio;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use mm_domain::jobs::JobState;
use mm_domain::library::LibraryRoot;

use super::journal::{Entry, State};
use super::*;
use crate::app::now;
use crate::settings::SecretError;
use crate::{Reply, SecretStore};

#[derive(Clone, Copy, PartialEq)]
enum Then {
    DriveIsAway,
    /// In the middle of the tags.
    DriveIsAwayTooEarly,
    /// Somebody else was faster.
    NameIsTaken,
}

/// The library folder in which the next change of a song is cut off.
static NEXT_CUT: Mutex<Vec<(PathBuf, Then)>> = Mutex::new(Vec::new());

/// Where it hurts most: the song has lost its name, and the new file is only a copy beside it.
pub(crate) fn cut(root: &Path, file: &Path) -> std::result::Result<(), TagWriteError> {
    let mut next = NEXT_CUT.lock().unwrap();
    let Some(index) = next.iter().position(|(next, _)| next == root) else { return Ok(()) };
    let (_, then) = next.remove(index);
    let song = root.join(file);
    if then == Then::DriveIsAwayTooEarly {
        let mut content = fs::read(&song).unwrap();
        // The first letter of a frame that the write has not reached.
        let place = content.windows(4).position(|name| name == b"TPE2" || name == b"TPE1").unwrap();
        content[place..place + 4].copy_from_slice(b"\0\0\0\0");
        fs::write(&song, content).unwrap();
        fs::rename(root, root.with_extension("away")).unwrap();
        return Err(TagWriteError::HalfWritten);
    }
    let copy = song.with_file_name(".mm-write-cut.tmp");
    fs::rename(&song, &copy).unwrap();
    match then {
        Then::DriveIsAway => fs::rename(root, root.with_extension("away")).unwrap(),
        Then::NameIsTaken => fs::write(&song, "of somebody else").unwrap(),
        Then::DriveIsAwayTooEarly => unreachable!(),
    }
    Err(TagWriteError::LeftBeside(copy))
}

struct NoSecrets;

impl SecretStore for NoSecrets {
    fn get(&self, _: &str) -> std::result::Result<Option<String>, SecretError> {
        Ok(None)
    }

    fn set(&self, _: &str, _: &str) -> std::result::Result<(), SecretError> {
        Err(SecretError)
    }

    fn remove(&self, _: &str) -> std::result::Result<(), SecretError> {
        Err(SecretError)
    }
}

fn wait<T>(reply: Reply<T>) -> T {
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(reply).unwrap()
}

fn library(music: &Path) -> Library {
    Library {
        id: LibraryId::NEW,
        name: "Music".to_owned(),
        kind: LibraryKind::Music,
        color: String::new(),
        icon: String::new(),
        roots: vec![LibraryRoot { id: RootId::NEW, path: music.to_owned() }],
        metadata_language: "en".to_owned(),
        set_info_folder: None,
        profile: None,
        rename_profile: None,
    }
}

fn until(what: &str, check: impl Fn() -> bool) {
    for _ in 0..1000 {
        if check() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never happened: {what}");
}

/// Nothing but the wait for the drive looks here: no scan is started.
#[test]
fn a_drive_that_comes_back_is_noticed_without_a_scan() {
    let temp = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    let (data, config, music) = (temp.path().join("data"), temp.path().join("config"), temp.path().join("Music"));
    fs::create_dir(&music).unwrap();
    let open = || App::open_with_secrets(&data, &config, Box::new(NoSecrets)).unwrap().0;
    let app = open();
    wait(app.save_library(library(&music)));
    let entry = Entry {
        number: 0,
        file: MediaFileId(1),
        root: RootId(1),
        root_path: music.clone(),
        path: PathBuf::from("Song.mp3"),
        before: TrackTags::default(),
        state: State::Open,
        is_restored: false,
    };
    let run = Run {
        id: TagRunId::default(),
        time: now(),
        library: LibraryId(1),
        album: AlbumId(1),
        title: String::new(),
        artist: String::new(),
        entries: vec![entry],
    };
    let run = run.create(&data).unwrap();
    run.save(&data).unwrap();
    fs::write(run.backup(&data, &run.entries[0]), "no real one").unwrap();
    drop(app);

    let state = || Run::load(&data, run.id).unwrap().entries[0].state;
    let _app = open();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(state(), State::Open);
    fs::write(music.join("Song.mp3"), "la").unwrap();
    until("somebody looks", || state() != State::Open);
    // The backup is no real one, so what counts is that somebody looked.
    assert_eq!(state(), State::Lost);
}

#[test]
fn a_song_that_a_lost_drive_cut_off_is_put_back_when_the_drive_is_back() {
    let temp = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    let (data, music) = (temp.path().join("data"), temp.path().join("Music"));
    let song = music.join("Foxes/Night/01.mp3");
    fs::create_dir_all(song.parent().unwrap()).unwrap();
    let tags = [("TITLE", "Dawn"), ("ARTIST", "Foxes"), ("ALBUM", "Night"), ("TRACKNUMBER", "1")];
    let mut content = audio::mp3(&tags, 40);
    // Room after the tags, as most programs leave it: so a write changes the file itself.
    let size = usize::from(content[9]);
    assert_eq!(content[6..9], [0, 0, 0]);
    content.splice(10 + size..10 + size, [0; 256]);
    content[8] = 2;
    fs::write(&song, content).unwrap();
    let before = fs::read(&song).unwrap();
    let app = App::open_with_secrets(&data, &temp.path().join("config"), Box::new(NoSecrets)).unwrap().0;
    let ended = || app.jobs().iter().all(|job| !matches!(job.progress.state, JobState::Queued | JobState::Running));
    let mut settings = wait(app.settings());
    settings.write_mp3_tags = true;
    wait(app.save_settings(settings));
    let library = wait(app.save_library(library(&music)));
    app.start_scan(library);
    until("the scan ends", ended);
    let album = wait(app.albums(Some(library)))[0].id;

    let cut_off = |then: Then, start: &dyn Fn()| {
        NEXT_CUT.lock().unwrap().push((music.clone(), then));
        start();
        until("the job ends", ended);
        assert_eq!(wait(app.tag_runs(None))[0].unfinished, 1);
        fs::rename(music.with_extension("away"), &music).unwrap();
        until("the song is back", || song.exists() && wait(app.tag_runs(None))[0].unfinished == 0);
        until("the jobs end", ended);
        assert!(!song.with_file_name(".mm-write-cut.tmp").exists());
    };
    let writes = wait(app.preview_tags(album, None, Arc::default())).unwrap();
    // Not written, and nothing is lost.
    cut_off(Then::DriveIsAwayTooEarly, &|| _ = app.start_tag_write(writes.clone()));
    assert_eq!(fs::read(&song).unwrap(), before);
    let writes = wait(app.preview_tags(album, None, Arc::default())).unwrap();
    cut_off(Then::DriveIsAway, &|| _ = app.start_tag_write(writes.clone()));
    assert_ne!(fs::read(&song).unwrap(), before);
    let run = wait(app.tag_runs(None))[0].id;
    cut_off(Then::DriveIsAway, &|| _ = app.start_tag_restore(run));
    assert_eq!(fs::read(&song).unwrap(), before);

    // Nothing is put in place any more, so nobody may promise it.
    NEXT_CUT.lock().unwrap().push((music.clone(), Then::NameIsTaken));
    let writes = wait(app.preview_tags(album, None, Arc::default())).unwrap();
    let job = app.start_tag_write(writes);
    until("the job ends", ended);
    let copy = song.with_file_name(".mm-write-cut.tmp");
    let errors: Vec<_> = app.job_errors(job).into_iter().map(|error| (error.label, error.code)).collect();
    assert_eq!(errors, [(copy.display().to_string(), ErrorCode::CopyBeside)]);
    assert!(copy.exists() && fs::read(&song).unwrap() == b"of somebody else");
}
