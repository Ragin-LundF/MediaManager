//! Opening, libraries, settings and the rename journal.

#![allow(clippy::unwrap_used, reason = "test helpers may panic too")]

mod common;

use std::path::{Path, PathBuf};

use common::{file, fixture, library, movie, saved_library};
use mm_domain::files::FileRole;
use mm_domain::ids::{ItemRef, MovieId, RootId, Timestamp};
use mm_domain::library::LibraryKind;
use mm_domain::profile::Profile;
use mm_domain::rename::{ConflictReason, ItemRename, RenameConflict, RenameOperation, RenamePlan, RenameRunState};
use mm_domain::settings::Settings;
use mm_store::{Error, Store};

#[test]
fn data_survives_a_restart_and_a_newer_database_is_refused_untouched() {
    let fixture = fixture();
    let path = fixture.folder.path().join("library.db");
    assert_eq!(fixture.store.settings().unwrap(), Settings::default());
    let settings = Settings { lock_edited_fields: false, ..Default::default() };
    fixture.store.save_settings(&settings).unwrap();
    drop(fixture.store);

    assert_eq!(Store::open(&path).unwrap().settings().unwrap(), settings);

    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.pragma_update(None, "user_version", 99).unwrap();
    assert!(matches!(Store::open(&path), Err(Error::NewerSchema { found: 99, .. })));
    let saved: i64 = connection.query_row("SELECT COUNT(*) FROM settings", [], |row| row.get(0)).unwrap();
    assert_eq!(saved, 1);
}

#[test]
fn reads_do_not_wait_for_the_writer() {
    let fixture = fixture();
    let blocker = rusqlite::Connection::open(fixture.folder.path().join("library.db")).unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE; DELETE FROM libraries;").unwrap();
    assert_eq!(fixture.store.libraries().unwrap().len(), 0);
}

#[test]
fn an_edited_library_keeps_the_items_of_the_roots_that_stay() {
    let fixture = fixture();
    let store = &fixture.store;
    let id = store.save_library(&library("Movies", LibraryKind::Movies, &["/a", "/b"])).unwrap();
    let mut saved = store.libraries().unwrap().remove(0);
    assert_eq!(saved.id, id);

    let mut second = movie(&saved, "Second", vec![]);
    second.root_id = saved.roots[1].id;
    store.save_movies(&[movie(&saved, "First", vec![]), second]).unwrap();

    saved.name = "Films".to_owned();
    saved.profile = Some(Profile { write_nfo: false, ..Default::default() });
    saved.set_info_folder = Some(PathBuf::from("/sets"));
    saved.roots.remove(0);
    saved.roots[0].path = PathBuf::from("/a");
    store.save_library(&saved).unwrap();

    assert_eq!(store.libraries().unwrap(), [saved]);
    let titles: Vec<String> = store.movie_rows(None).unwrap().into_iter().map(|row| row.title).collect();
    assert_eq!(titles, ["Second"]);
}

#[test]
fn overlapping_roots_are_rejected_with_the_library_that_uses_them() {
    let fixture = fixture();
    let store = &fixture.store;
    store.save_library(&library("Movies", LibraryKind::Movies, &["/media/movies"])).unwrap();
    for path in ["/media/movies", "/media/movies/kids", "/media"] {
        let error = store.save_library(&library("Kids", LibraryKind::Movies, &[path])).unwrap_err();
        assert!(matches!(&error, Error::RootOverlaps { library, .. } if library == "Movies"), "{path}: {error}");
    }
    let nested = library("Series", LibraryKind::Tv, &["/tv", "/tv/kids"]);
    assert!(matches!(store.save_library(&nested), Err(Error::RootOverlaps { .. })));
    store.save_library(&library("Kids", LibraryKind::Movies, &["/media/movies-kids"])).unwrap();
    assert_eq!(store.libraries().unwrap().len(), 2, "a rejected library leaves nothing behind");
}

#[test]
fn removing_a_library_removes_only_its_rows() {
    let fixture = fixture();
    let store = &fixture.store;
    let gone = saved_library(store, "gone", LibraryKind::Movies);
    let kept = saved_library(store, "kept", LibraryKind::Movies);
    for library in [&gone, &kept] {
        store.save_movies(&[movie(library, "Movie", vec![file(library, "Movie/m.mkv", FileRole::Video)])]).unwrap();
    }
    store.remove_library(gone.id).unwrap();

    assert_eq!(store.movie_rows(None).unwrap().iter().map(|row| row.library_id).collect::<Vec<_>>(), [kept.id]);
    assert_eq!(store.known_files(gone.id).unwrap().len(), 0);
    assert_eq!(store.known_files(kept.id).unwrap().len(), 1);
}

fn rename(item: i64, root_id: RootId, to: &str, conflicts: Vec<RenameConflict>) -> ItemRename {
    ItemRename {
        item: ItemRef::Movie(MovieId(item)),
        also: Vec::new(),
        root_id,
        operations: vec![
            RenameOperation::CreateFolder { path: PathBuf::from("New") },
            RenameOperation::Move { from: PathBuf::from("old.mkv"), to: PathBuf::from(to) },
        ],
        conflicts,
    }
}

#[test]
fn the_journal_holds_what_an_undo_needs() {
    let fixture = fixture();
    let store = &fixture.store;
    let root = saved_library(store, "Movies", LibraryKind::Movies).roots[0].id;
    let conflict = RenameConflict { path: PathBuf::from("New/b.mkv"), reason: ConflictReason::TargetExists };
    let mut plan =
        RenamePlan { items: vec![rename(1, root, "New/a.mkv", vec![]), rename(2, root, "New/b.mkv", vec![conflict])] };
    plan.items[0].also = vec![ItemRef::Movie(MovieId(3))];
    let run = store.begin_rename(&plan, Timestamp(5)).unwrap();

    let operations = store.rename_operations(run).unwrap();
    assert_eq!(
        operations.iter().map(|entry| &entry.operation).collect::<Vec<_>>(),
        [&plan.items[0].operations[0], &plan.items[0].operations[1]]
    );
    assert!(operations.iter().all(|entry| entry.also == plan.items[0].also));
    store.mark_rename_operations(&[operations[0].id], true).unwrap();
    let done: Vec<bool> = store.rename_operations(run).unwrap().iter().map(|entry| entry.done).collect();
    assert_eq!(done, [true, false]);

    let history = store.rename_runs().unwrap();
    assert_eq!((history[0].state, history[0].item_count), (RenameRunState::Open, 1));
    store.set_rename_run_state(run, RenameRunState::Undone).unwrap();
    assert_eq!(store.rename_runs().unwrap()[0].state, RenameRunState::Undone);
}

#[test]
fn only_reachable_videos_without_data_wait_for_a_probe() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Movies", LibraryKind::Movies);
    let files = vec![
        file(&library, "M/a.mkv", FileRole::Video),
        file(&library, "M/b.mkv", FileRole::Video),
        file(&library, "M/m.nfo", FileRole::Nfo),
    ];
    store.save_movies(&[movie(&library, "M", files)]).unwrap();
    let waiting = store.unprobed_videos(library.id).unwrap();
    assert_eq!(
        waiting.iter().map(|(_, path)| path.as_path()).collect::<Vec<_>>(),
        [Path::new("/media/Movies/M/a.mkv"), Path::new("/media/Movies/M/b.mkv")]
    );
    assert_eq!(store.file_path(waiting[0].0).unwrap().as_deref(), Some(waiting[0].1.as_path()));

    store.save_media_infos(&[(waiting[0].0, common::info(1920, 1080, &[], &["de"]))]).unwrap();
    assert_eq!(store.unprobed_videos(library.id).unwrap(), waiting[1..]);
    store.set_root_offline(library.roots[0].id, true).unwrap();
    assert_eq!(store.unprobed_videos(library.id).unwrap().len(), 0);
    assert_eq!(store.offline_roots().unwrap(), [library.roots[0].id].into());
}

#[test]
fn a_damaged_nfo_stays_marked_until_it_was_read_again() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Movies", LibraryKind::Movies);
    let nfo = file(&library, "Heat/heat.nfo", FileRole::Nfo);
    let id = store.save_movies(&[movie(&library, "Heat", vec![nfo])]).unwrap()[0];
    let movie = store.movie(id).unwrap().unwrap();
    let (root, nfo) = (library.roots[0].id, &movie.files[0]);

    store.set_files_damaged(root, &[(nfo.path.clone(), true)]).unwrap();
    store.save_movies(std::slice::from_ref(&movie)).unwrap();
    assert!(store.is_file_damaged(nfo.id).unwrap());

    store.set_files_damaged(root, &[(nfo.path.clone(), false)]).unwrap();
    assert!(!store.is_file_damaged(nfo.id).unwrap());
}
