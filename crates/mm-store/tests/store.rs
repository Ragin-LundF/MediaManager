//! Opening, libraries, settings and the rename journal.

#![allow(clippy::unwrap_used, reason = "test helpers may panic too")]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{file, fixture, library, movie, saved_library, show};
use mm_domain::files::{FileRole, KnownFolder, MediaFile};
use mm_domain::ids::{ItemRef, MovieId, RootId, Timestamp};
use mm_domain::library::LibraryKind;
use mm_domain::movies::Movie;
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
fn a_library_can_become_mixed_but_not_change_back() {
    let fixture = fixture();
    let store = &fixture.store;
    let mut library = saved_library(store, "Movies", LibraryKind::Movies);
    for (wanted, stored) in [
        (LibraryKind::Tv, LibraryKind::Movies),
        (LibraryKind::Mixed, LibraryKind::Mixed),
        (LibraryKind::Movies, LibraryKind::Mixed),
    ] {
        library.kind = wanted;
        store.save_library(&library).unwrap();
        assert_eq!(store.libraries().unwrap()[0].kind, stored);
    }
}

#[test]
fn what_the_user_said_about_a_folder_replaces_what_is_below() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "All", LibraryKind::Mixed);
    let root_id = library.roots[0].id;
    let folder = |folder: &str, is_show| KnownFolder { root_id, folder: folder.into(), is_show };
    store.save_shows(&[show(&library, "Dark", vec![])]).unwrap();
    let films = store.save_movies(&[movie(&library, "Heat", vec![]), movie(&library, "Up", vec![])]).unwrap();
    store.set_folder_kinds(&[folder("TV", true), folder("TV/Lost", false), folder("TV 2", false)], &[]).unwrap();
    let known = || {
        let mut known = store.known_folders(library.id).unwrap();
        known.sort_by(|a, b| a.folder.cmp(&b.folder));
        known
    };
    let dark = known().remove(0);
    assert!(dark.is_show && dark.folder.ends_with("Dark"));
    assert_eq!(known()[1..], [folder("TV", true), folder("TV/Lost", false), folder("TV 2", false)]);

    store.set_folder_kinds(&[folder("TV", false)], &[ItemRef::Movie(films[0])]).unwrap();
    assert_eq!(known()[1..], [folder("TV", false), folder("TV 2", false)]);
    assert_eq!((store.movie(films[0]).unwrap(), store.movie(films[1]).unwrap().is_some()), (None, true));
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
        stays: Vec::new(),
        stamp: 0,
    }
}

#[test]
fn the_journal_holds_what_an_undo_needs() {
    let fixture = fixture();
    let store = &fixture.store;
    let root = saved_library(store, "Movies", LibraryKind::Movies).roots[0].id;
    let conflict = RenameConflict { path: PathBuf::from("New/b.mkv"), reason: ConflictReason::TargetExists };
    let mut plan = RenamePlan {
        items: vec![rename(1, root, "New/a.mkv", vec![]), rename(2, root, "New/b.mkv", vec![conflict])],
        ..RenamePlan::default()
    };
    plan.items[0].also = vec![ItemRef::Movie(MovieId(3))];
    let run = store.begin_rename(&plan, Timestamp(5)).unwrap();

    let operations = store.rename_operations(run).unwrap();
    assert_eq!(
        operations.iter().map(|entry| &entry.operation).collect::<Vec<_>>(),
        [&plan.items[0].operations[0], &plan.items[0].operations[1]]
    );
    assert!(operations.iter().all(|entry| entry.also == plan.items[0].also));
    store.announce_rename_operation(operations[0].id).unwrap();
    let done: Vec<bool> = store.rename_operations(run).unwrap().iter().map(|entry| entry.done).collect();
    assert_eq!(done, [true, false]);

    let history = store.rename_runs().unwrap();
    assert_eq!((history[0].state, history[0].item_count), (RenameRunState::Open, 1));
    assert_eq!((history[0].title_count, history[0].move_count), (1, 1));
    assert_eq!(store.libraries().unwrap()[0].id, history[0].library_id);
    store.set_rename_run_state(run, RenameRunState::Undone).unwrap();
    assert_eq!(store.rename_runs().unwrap()[0].state, RenameRunState::Undone);
}

#[test]
fn a_noted_rename_moves_the_paths_and_an_undo_brings_them_back() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Movies", LibraryKind::Movies);
    let video = |path: &str| file(&library, path, FileRole::Video);
    let moved =
        Movie { folder: "Old%".into(), ..movie(&library, "Old", vec![video("Old%/a.mkv"), video("Old%/x/b.srt")]) };
    let near = Movie { folder: "Old%2".into(), ..movie(&library, "Near", vec![video("Old%2/a.mkv")]) };
    let stale = movie(&library, "New", vec![MediaFile { missing: true, ..video("New/a.mkv") }]);
    let ids = store.save_movies(&[moved, near, stale]).unwrap();
    let mut item = rename(ids[0].0, library.roots[0].id, "New", vec![]);
    item.operations = vec![RenameOperation::Move { from: "Old%".into(), to: "New".into() }];
    let run = store.begin_rename(&RenamePlan { items: vec![item], ..RenamePlan::default() }, Timestamp(5)).unwrap();
    let operation = store.rename_operations(run).unwrap()[0].id;
    let paths = |index: usize| {
        let movie = store.movie(ids[index]).unwrap().unwrap();
        let files = movie.files.iter().map(|file| file.path.display().to_string());
        std::iter::once(movie.folder.display().to_string()).chain(files).collect::<Vec<_>>()
    };

    // The second note must not move anything again.
    for _ in 0..2 {
        store.note_rename_operation(operation, true).unwrap();
        assert_eq!(paths(0), ["New", "New/a.mkv", "New/x/b.srt"]);
    }
    assert_eq!(paths(1), ["Old%2", "Old%2/a.mkv"]);
    assert_eq!(paths(2), ["New"]);
    store.note_rename_operation(operation, false).unwrap();
    assert_eq!(paths(0), ["Old%", "Old%/a.mkv", "Old%/x/b.srt"]);
    assert!(!store.rename_operations(run).unwrap()[0].done);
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

#[test]
fn a_rehearsal_sees_its_own_changes_and_leaves_none() {
    let fixture = fixture();
    let store = &fixture.store;
    let library = saved_library(store, "Movies", LibraryKind::Movies);
    let id = store.save_movies(&[movie(&library, "Heat", vec![])]).unwrap()[0];
    let before = store.movie(id).unwrap().unwrap();
    let live = Arc::new(Store::open(&fixture.folder.path().join("library.db")).unwrap());
    let copy = Arc::new(live.copy().unwrap());

    for rehearsed in [&live, &copy, &copy] {
        let seen = rehearsed.rehearse(|changing| {
            let mut changed = before.clone();
            changed.metadata.title = "Ran".to_owned();
            changing.save_movies(&[changed, movie(&library, "Up", vec![])]).unwrap();
            // A step that fails takes back only itself.
            let gone = Movie { id: MovieId(999), ..movie(&library, "Gone", vec![]) };
            assert!(changing.save_movies(&[movie(&library, "Alien", vec![]), gone]).is_err());
            if Arc::ptr_eq(rehearsed, &copy) {
                live.save_movies(std::slice::from_ref(&before)).expect("a copy keeps nobody from writing");
            }
            (changing.movie(id).unwrap().unwrap().metadata.title, changing.movie_rows(None).unwrap().len())
        });

        assert_eq!(seen.unwrap(), ("Ran".to_owned(), 2));
        assert_eq!(rehearsed.movie(id).unwrap().unwrap(), before);
        assert_eq!(rehearsed.movie_rows(None).unwrap().len(), 1);
    }
    // The store can be written again.
    live.save_movies(&[before]).unwrap();
}
