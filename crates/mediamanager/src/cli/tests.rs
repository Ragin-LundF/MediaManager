//! Calls on temp folders, with invented providers.

use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use gpui_kit::block_on;
use mm_app::App;
use mm_domain::ids::{LibraryId, RootId};
use mm_domain::library::{Library, LibraryKind, LibraryRoot};
use mm_domain::rows::AttentionFlag;
use tempfile::TempDir;

use super::arguments::{Request, Work};
use super::run::{Console, End, plain, run};
use crate::ui_tests::providers::World;

#[path = "../../../mm-probe/tests/common/audio.rs"]
#[allow(dead_code, reason = "FLAC files are not needed here")]
pub mod audio;

#[derive(Clone, Default)]
struct Paper(Arc<Mutex<Vec<u8>>>);

impl Write for Paper {
    fn write(&mut self, text: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(text);
        Ok(text.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn open(folder: &Path) -> App {
    let (app, _) = App::open_with(
        &folder.join("data"),
        &folder.join("config"),
        Box::new(World::default()),
        Box::new(World::default()),
    )
    .unwrap();
    app
}

fn add_library(app: &App, name: &str, folder: &Path) {
    add_library_of(app, LibraryKind::Movies, name, folder);
}

fn add_library_of(app: &App, kind: LibraryKind, name: &str, folder: &Path) {
    std::fs::create_dir_all(folder).unwrap();
    let library = Library {
        id: LibraryId::NEW,
        name: name.to_owned(),
        kind,
        color: "teal".to_owned(),
        icon: "film".to_owned(),
        roots: vec![LibraryRoot { id: RootId::NEW, path: folder.to_owned() }],
        metadata_language: "en".to_owned(),
        set_info_folder: None,
        profile: None,
        rename_profile: None,
    };
    block_on(app.save_library(library)).unwrap();
}

/// The end, and the paths in the list without their first word.
fn call(app: &App, work: Work, libraries: &[&str], write: bool) -> (End, Vec<String>) {
    let libraries = libraries.iter().map(|name| (*name).to_owned()).collect();
    ask(app, &Request { work, libraries, write, trash: false })
}

fn ask(app: &App, request: &Request) -> (End, Vec<String>) {
    let (output, problems) = (Paper::default(), Paper::default());
    let mut console = Console { output: Box::new(output.clone()), problems: Box::new(problems.clone()) };
    let end = run(app, request, &mut console);
    let output = String::from_utf8(output.0.lock().unwrap().clone()).unwrap();
    assert!(!problems.0.lock().unwrap().is_empty(), "it says how it ended");
    (end, output.lines().map(|line| line.split_once('\t').unwrap().1.to_owned()).collect())
}

fn with_movies(names: &[&str]) -> (TempDir, App) {
    let folder = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    let app = open(folder.path());
    add_library(&app, "Movies", &folder.path().join("Movies"));
    for name in names {
        std::fs::write(folder.path().join("Movies").join(name), *name).unwrap();
    }
    (folder, app)
}

fn files(folder: &Path) -> Vec<String> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        if path.is_dir() {
            files.extend(self::files(&path).into_iter().map(|file| format!("{name}/{file}")));
        } else {
            files.push(name);
        }
    }
    files.sort();
    files
}

#[test]
fn files_change_only_with_the_word_for_it() {
    let (folder, app) = with_movies(&["heat.1995.mkv", "up.2009.mkv"]);
    let movies = folder.path().join("Movies");
    let start = files(&movies);
    assert_eq!(call(&app, Work::Scan, &["movies"], false), (End::Fine, vec![]));
    assert_eq!(block_on(app.movies(None)).unwrap().len(), 2);

    let (end, listed) = call(&app, Work::Match, &[], false);
    assert_eq!((end, files(&movies)), (End::Fine, start.clone()));
    assert_ne!(listed, Vec::<String>::new());
    assert!(
        block_on(app.movies(None)).unwrap().iter().all(|row| { row.attention.contains(&AttentionFlag::Unidentified) })
    );
    assert_eq!(call(&app, Work::Match, &[], true), (End::Fine, vec![]));
    let matched = files(&movies);
    assert!(matched.len() > start.len(), "{matched:?}");
    assert_eq!(call(&app, Work::Match, &[], true).1, Vec::<String>::new());
    assert_eq!(files(&movies), matched, "what is matched stays");

    let (end, listed) = call(&app, Work::Rename, &["Movies"], false);
    assert_eq!((end, files(&movies)), (End::Fine, matched.clone()));
    assert!(listed.iter().any(|line| line.starts_with("heat.1995.mkv\t")), "{listed:?}");
    let (end, done) = call(&app, Work::Rename, &["Movies"], true);
    assert_eq!((end, &done), (End::Fine, &listed));
    for line in &done {
        let (from, to) = line.split_once('\t').unwrap();
        assert!(!movies.join(from).exists() && movies.join(to).exists(), "{line}");
    }
    assert_eq!(call(&app, Work::Rename, &[], true), (End::Fine, vec![]));
}

#[test]
fn unwanted_files_go_only_with_the_word_for_it() {
    let (folder, app) = with_movies(&[]);
    let movies = folder.path().join("Movies");
    std::fs::create_dir(movies.join("heat.1995")).unwrap();
    for name in ["heat.mkv", "advert.txt"] {
        std::fs::write(movies.join("heat.1995").join(name), name).unwrap();
    }
    let mut settings = block_on(app.settings()).unwrap();
    settings.default_profile.templates.unwanted_files = vec!["*.txt".to_owned()];
    block_on(app.save_settings(settings)).unwrap();
    call(&app, Work::Scan, &[], false);
    let has_advert = || files(&movies).iter().any(|file| file.ends_with("advert.txt"));
    let is_listed = |list: &[String]| list.iter().any(|line| line.ends_with("advert.txt"));
    let rename = |write, trash| ask(&app, &Request { work: Work::Rename, libraries: Vec::new(), write, trash });

    assert!(is_listed(&rename(false, true).1));
    assert!(!is_listed(&rename(false, false).1));
    let (end, done) = rename(true, false);
    assert!(end == End::Fine && !done.is_empty() && !is_listed(&done) && has_advert(), "{done:?}");
    let (end, done) = rename(true, true);
    assert!(end == End::Fine && is_listed(&done) && !has_advert(), "{done:?}");
}

#[test]
fn the_end_says_what_went_wrong() {
    let (folder, app) = with_movies(&["heat.1995.mkv"]);
    assert_eq!(call(&app, Work::Scan, &["Movie"], false).0, End::Misused);
    add_library(&app, "MOVIES", &folder.path().join("Other"));
    assert_eq!(call(&app, Work::Scan, &["Movies"], false).0, End::Misused, "which of them?");
    assert_eq!(call(&app, Work::Scan, &[], false).0, End::Fine);
    // Both movies would get the same name.
    std::fs::create_dir(folder.path().join("Movies/copy")).unwrap();
    std::fs::write(folder.path().join("Movies/copy/heat.1995.mkv"), "other").unwrap();
    call(&app, Work::Scan, &[], false);
    assert_eq!(call(&app, Work::Rename, &[], true).0, End::Problems);
    std::fs::remove_dir_all(folder.path().join("Other")).unwrap();
    assert!(call(&app, Work::Scan, &[], false).0 > End::Fine, "the drive is gone");
    drop(app);
    let empty = tempfile::tempdir().unwrap();
    assert_eq!(call(&open(empty.path()), Work::Scan, &[], false).0, End::Failed);
}

#[test]
fn a_hint_is_no_problem() {
    let folder = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    let (app, music) = (open(folder.path()), folder.path().join("Music"));
    for artist in ["Foxes", "Bears"] {
        std::fs::create_dir_all(music.join("Pack").join(artist)).unwrap();
        let track = audio::mp3(&[("ARTIST", artist), ("ALBUM", artist), ("TRACKNUMBER", "1")], 5);
        std::fs::write(music.join("Pack").join(artist).join("1.mp3"), track).unwrap();
    }
    std::fs::write(music.join("Pack/artist.nfo"), "<artist><title>Pack</title></artist>").unwrap();
    add_library_of(&app, LibraryKind::Music, "Music", &music);
    let (output, problems) = (Paper::default(), Paper::default());
    let mut console = Console { output: Box::new(output), problems: Box::new(problems.clone()) };
    let request = Request { work: Work::Scan, libraries: Vec::new(), write: false, trash: false };
    assert_eq!(run(&app, &request, &mut console), End::Fine);
    let said = String::from_utf8(problems.0.lock().unwrap().clone()).unwrap();
    assert!(said.contains("Pack/artist.nfo"), "{said}");
}

#[test]
fn a_name_stays_in_its_line() {
    assert_eq!(plain("a\nb\tc\u{1b}[2J"), "a\u{fffd}b\u{fffd}c\u{fffd}[2J");
    assert_eq!(plain("gp4.\u{202e}vkm\u{2066}\u{200f}"), "gp4.\u{fffd}vkm\u{fffd}\u{fffd}");
}
