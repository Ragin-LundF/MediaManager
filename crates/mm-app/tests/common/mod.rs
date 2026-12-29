//! An app on temp folders, without keychain, `ffprobe` and `yt-dlp`.
#![allow(dead_code, clippy::unwrap_used, reason = "every test file uses its own part, and helpers may panic too")]

#[path = "../../../mm-providers/src/test_server.rs"]
pub mod test_server;
pub mod world;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_channel::Receiver;
use mm_app::{App, AppEvent, Files, KeychainError, Reply, Result, ScrapeOptions, SecretStore};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, JobId, LibraryId, RootId};
use mm_domain::jobs::{JobKind, JobState};
use mm_domain::library::{Library, LibraryKind, LibraryRoot};
use mm_domain::metadata::Provider;
use mm_domain::movies::MovieSet;
use mm_domain::rows::MovieRow;
use mm_domain::scraped::ScrapedMovieSet;
use mm_store::Store;
use tempfile::TempDir;
use world::{World, id, in_set, movie, picture};

#[derive(Clone, Default)]
pub struct Secrets(pub Arc<Mutex<HashMap<String, String>>>);

impl SecretStore for Secrets {
    fn get(&self, name: &str) -> std::result::Result<Option<String>, KeychainError> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }

    fn set(&self, name: &str, secret: &str) -> std::result::Result<(), KeychainError> {
        self.0.lock().unwrap().insert(name.to_owned(), secret.to_owned());
        Ok(())
    }

    fn remove(&self, name: &str) -> std::result::Result<(), KeychainError> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

pub struct Fixture {
    pub app: App,
    pub events: Receiver<AppEvent>,
    pub secrets: Secrets,
    pub world: World,
    pub folder: TempDir,
}

pub fn fixture() -> Fixture {
    let folder = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    let secrets = Secrets::default();
    let world = World::default();
    let data = folder.path().join("data");
    let (app, events) =
        App::open_with(&data, &folder.path().join("config"), Box::new(secrets.clone()), Box::new(world.clone()))
            .unwrap();
    let fixture = Fixture { app, events, secrets, world, folder };
    let mut settings = wait(fixture.app.settings()).unwrap();
    settings.scan.ffprobe_path = Some(fixture.folder.path().join("no-ffprobe"));
    settings.trailers.ytdlp_path = Some(fixture.folder.path().join("no-yt-dlp"));
    wait(fixture.app.save_settings(settings)).unwrap();
    fixture
}

pub fn wait<T>(reply: Reply<T>) -> Result<T> {
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(reply)
}

pub fn library(name: &str, kind: LibraryKind, roots: &[&Path]) -> Library {
    Library {
        id: LibraryId::NEW,
        name: name.to_owned(),
        kind,
        color: "teal".to_owned(),
        icon: "film".to_owned(),
        roots: roots.iter().map(|path| LibraryRoot { id: RootId::NEW, path: path.to_path_buf() }).collect(),
        metadata_language: "de".to_owned(),
        set_info_folder: None,
        profile: None,
        rename_profile: None,
    }
}

/// A library `Movies` with these files, scanned.
pub fn movies_in(files: &[(&str, &str)]) -> (Fixture, LibraryId) {
    let fixture = fixture().with_key();
    for (path, content) in files {
        fixture.write(&format!("Movies/{path}"), content);
    }
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    (fixture, library)
}

pub fn scrape(fixture: &Fixture, library: LibraryId, title: &str) -> Vec<(String, mm_domain::jobs::ErrorCode)> {
    let item = ItemRef::Movie(fixture.movie(library, title).id);
    fixture.finish(fixture.app.start_scrape(library, vec![item], ScrapeOptions::default(), Files::Write))
}

/// Two movies in the set "Alien Collection", with a folder for the files of sets.
pub fn with_info_folder(info: &str) -> (Fixture, LibraryId, MovieSet) {
    let fixture = fixture().with_key();
    fixture.write("Movies/Alien (1979)/a.mkv", "a");
    fixture.write("Movies/Aliens (1986)/b.mkv", "bb");
    std::fs::create_dir_all(fixture.path(info)).unwrap();
    let mut movies = library("Movies", LibraryKind::Movies, &[&fixture.path("Movies")]);
    movies.set_info_folder = Some(fixture.path(info));
    let library = wait(fixture.app.save_library(movies)).unwrap();
    fixture.scan(library);
    fixture.world.add_movie(in_set(movie("348", "Alien", 1979), "8091", "Alien Collection"));
    fixture.world.add_movie(in_set(movie("679", "Aliens", 1986), "8091", "Alien Collection"));
    let items = fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    let options = ScrapeOptions { artwork: false, ..ScrapeOptions::default() };
    fixture.finish(fixture.app.start_scrape(library, items, options, Files::Write));
    let set = wait(fixture.app.movie_sets()).unwrap().remove(0);
    (fixture, library, set)
}

pub fn scraped_set() -> ScrapedMovieSet {
    ScrapedMovieSet {
        name: "Alien Collection".to_owned(),
        plot: Some("In space.".to_owned()),
        ids: vec![id(Provider::Tmdb, "8091")],
        artwork: vec![picture(ArtworkKind::Poster, "https://images.test/set.jpg")],
        movies: Vec::new(),
    }
}

impl Fixture {
    pub fn path(&self, relative: &str) -> PathBuf {
        self.folder.path().join(relative)
    }

    pub fn write(&self, relative: &str, content: &str) {
        self.write_bytes(relative, content.as_bytes());
    }

    pub fn write_bytes(&self, relative: &str, content: &[u8]) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    pub fn with_key(self) -> Self {
        self.add_key("tmdb");
        self
    }

    pub fn add_key(&self, provider: &str) {
        self.secrets.0.lock().unwrap().insert(format!("api-key-{provider}"), "secret".to_owned());
    }

    pub fn change_settings(&self, change: impl FnOnce(&mut mm_domain::settings::ScrapeSettings)) {
        let mut settings = wait(self.app.settings()).unwrap();
        change(&mut settings.scrape);
        wait(self.app.save_settings(settings)).unwrap();
    }

    pub fn change_all_settings(&self, change: impl FnOnce(&mut mm_domain::settings::Settings)) {
        let mut settings = wait(self.app.settings()).unwrap();
        change(&mut settings);
        wait(self.app.save_settings(settings)).unwrap();
    }

    pub fn change_profile(&self, change: impl FnOnce(&mut mm_domain::profile::Profile)) {
        let mut settings = wait(self.app.settings()).unwrap();
        change(&mut settings.default_profile);
        wait(self.app.save_settings(settings)).unwrap();
    }

    /// Ends the app and starts it again on the same data.
    pub fn reopen(self) -> Self {
        let Self { app, secrets, world, folder, .. } = self;
        drop(app);
        let data = folder.path().join("data");
        let (app, events) =
            App::open_with(&data, &folder.path().join("config"), Box::new(secrets.clone()), Box::new(world.clone()))
                .unwrap();
        Self { app, events, secrets, world, folder }
    }

    pub fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path(relative)).unwrap()
    }

    /// All files below a folder, relative to it and sorted.
    pub fn files(&self, folder: &str) -> Vec<String> {
        fn collect(folder: &Path, root: &Path, files: &mut Vec<String>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    collect(&path, root, files);
                } else {
                    files.push(path.strip_prefix(root).unwrap().to_str().unwrap().to_owned());
                }
            }
        }
        let (root, mut files) = (self.path(folder), Vec::new());
        collect(&root, &root, &mut files);
        files.sort();
        files
    }

    /// Waits for a job and those it started, and gives its errors: the label and the code.
    pub fn finish(&self, job: JobId) -> Vec<(String, mm_domain::jobs::ErrorCode)> {
        self.end_of(job);
        while let Some(next) =
            self.app.jobs().iter().find(|job| matches!(job.progress.state, JobState::Queued | JobState::Running))
        {
            self.end_of(next.progress.id);
        }
        self.app.job_errors(job).into_iter().map(|error| (error.label, error.code)).collect()
    }

    pub fn movie(&self, library: LibraryId, title: &str) -> mm_domain::movies::Movie {
        let row = self.movies(library).into_iter().find(|movie| movie.title == title).unwrap();
        wait(self.app.movie(row.id)).unwrap().unwrap()
    }

    /// A library with the folder of the same name.
    pub fn add_library(&self, name: &str, kind: LibraryKind) -> LibraryId {
        fs::create_dir_all(self.path(name)).unwrap();
        wait(self.app.save_library(library(name, kind, &[&self.path(name)]))).unwrap()
    }

    /// Scans to the end, with the probe job that follows, and gives the state, and the label and code of each error.
    pub fn scan(&self, library: LibraryId) -> (JobState, Vec<(String, mm_domain::jobs::ErrorCode)>) {
        let job = self.app.start_scan(library);
        self.end_of(job);
        while let Some(probe) = self.app.jobs().iter().find(|job| {
            job.progress.kind == JobKind::Probe && matches!(job.progress.state, JobState::Queued | JobState::Running)
        }) {
            self.end_of(probe.progress.id);
        }
        let errors = self.app.job_errors(job).into_iter().map(|error| (error.label, error.code)).collect();
        (self.state(job), errors)
    }

    pub fn end_of(&self, job: JobId) -> JobState {
        for _ in 0..90_000 {
            if !matches!(self.state(job), JobState::Queued | JobState::Running) {
                return self.state(job);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the job does not end");
    }

    fn state(&self, job: JobId) -> JobState {
        self.app.jobs().iter().find(|status| status.progress.id == job).unwrap().progress.state
    }

    /// Sorted by title.
    pub fn movies(&self, library: LibraryId) -> Vec<MovieRow> {
        let mut movies = wait(self.app.movies(Some(library))).unwrap();
        movies.sort_by(|a, b| a.title.cmp(&b.title));
        movies
    }

    pub fn titles(&self, library: LibraryId) -> Vec<String> {
        self.movies(library).into_iter().map(|movie| movie.title).collect()
    }

    /// A second connection, to change items as later use cases will do.
    pub fn store(&self) -> Store {
        Store::open(&self.path("data/library.db")).unwrap()
    }
}
