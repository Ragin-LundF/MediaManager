//! Rescans: what changed, what is gone, and what is only out of reach.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use common::{Library, all_files, id_of, movies, remember};
use mm_domain::files::KnownFile;
use mm_domain::ids::{MediaFileId, Timestamp};
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_scan::{FileChange, Only, RootScan, ScanError, ScanRequest, scan_root};

const FILES: &[&str] =
    &["Heat (1995)/Heat.mkv", "Heat (1995)/Heat.nfo", "Up (2009)/VIDEO_TS/VIDEO_TS.IFO", "loose.mkv", "loose.nfo"];

fn library() -> Library {
    Library::new(LibraryKind::Movies, FILES)
}

#[test]
fn an_unchanged_library_gives_an_empty_result() {
    let library = library();
    let known = remember(&library.scan(&[]));
    assert_eq!(known.len(), 5);
    assert_eq!(library.scan(&known), RootScan::default());
}

#[test]
fn only_folders_with_changes_are_reported() {
    let library = library();
    let known = remember(&library.scan(&[]));
    library.write("Heat (1995)/Heat.nfo", "changed");
    library.write("Heat (1995)/poster.jpg", "");
    let scan = library.scan(&known);
    assert_eq!(movies(&scan), [("Heat", vec!["Heat.mkv"])]);
    let change = |name: &str| {
        let path = Path::new("Heat (1995)").join(name);
        all_files(&scan).into_iter().find(|file| file.path == path).unwrap().change
    };
    assert_eq!(change("Heat.mkv"), FileChange::Unchanged(id_of(&known, "Heat (1995)/Heat.mkv")));
    assert_eq!(change("Heat.nfo"), FileChange::Changed(id_of(&known, "Heat (1995)/Heat.nfo")));
    assert_eq!(change("poster.jpg"), FileChange::New);
}

#[test]
fn a_change_inside_a_disc_is_a_change_of_the_disc() {
    let library = library();
    let known = remember(&library.scan(&[]));
    library.write("Up (2009)/VIDEO_TS/VTS_01_1.VOB", "new");
    assert_eq!(movies(&library.scan(&known)), [("Up", vec!["VIDEO_TS"])]);
}

#[test]
fn vanished_files_are_missing_until_they_come_back() {
    let library = library();
    let mut known = remember(&library.scan(&[]));
    let id = id_of(&known, "Heat (1995)/Heat.nfo");
    let (path, away) = (library.path("Heat (1995)/Heat.nfo"), library.path("../away"));
    fs::rename(&path, &away).unwrap();
    let scan = library.scan(&known);
    assert_eq!(scan.missing, [id]);
    assert_eq!(movies(&scan), [("Heat", vec!["Heat.mkv"])]);

    known.iter_mut().find(|file| file.id == id).unwrap().missing = true;
    assert_eq!(library.scan(&known), RootScan::default());

    fs::rename(&away, &path).unwrap();
    let scan = library.scan(&known);
    assert!(all_files(&scan).iter().any(|file| file.change == FileChange::Changed(id)));
}

#[test]
fn an_unreachable_or_suddenly_empty_root_is_offline() {
    let library = library();
    let known = remember(&library.scan(&[]));
    fs::remove_dir_all(&library.root.path).unwrap();
    assert_eq!(library.try_scan(&known), Err(ScanError::Offline(ErrorCode::NotFound)));
    fs::create_dir(&library.root.path).unwrap();
    library.write(".DS_Store", "");
    assert_eq!(library.try_scan(&known), Err(ScanError::Offline(ErrorCode::NotFound)));
    // A new library may be empty.
    assert_eq!(library.scan(&[]), RootScan::default());
}

#[cfg(unix)]
#[test]
fn files_in_an_unreadable_folder_are_not_missing() {
    use std::os::unix::fs::PermissionsExt;

    let library = library();
    let known = remember(&library.scan(&[]));
    let folder = library.path("Heat (1995)");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o000)).unwrap();
    let scan = library.scan(&known);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(scan.missing, []);
    assert_eq!(scan.movies, []);
    let errors: Vec<_> = scan.errors.iter().map(|error| (error.label.as_str(), error.code)).collect();
    assert_eq!(errors, [("Heat (1995)", ErrorCode::PermissionDenied)]);
}

#[cfg(unix)]
#[test]
fn links_are_followed_without_loops() {
    use std::os::unix::fs::symlink;

    let library = library();
    let outside = library.path("../outside");
    fs::create_dir_all(outside.join("Ran (1985)")).unwrap();
    fs::write(outside.join("Ran (1985)/Ran.mkv"), "").unwrap();
    symlink(&outside, library.path("linked")).unwrap();
    symlink(&library.root.path, outside.join("back")).unwrap();
    symlink(&outside, outside.join("self")).unwrap();
    symlink(library.path("Heat (1995)"), library.path("again")).unwrap();
    let known = {
        let scan = library.scan(&[]);
        assert_eq!(movies(&scan).iter().map(|(title, _)| *title).collect::<Vec<_>>(), ["Heat", "Ran", "Up", "loose"]);
        remember(&scan)
    };

    // The disk behind the link is gone: its files are out of reach, not deleted.
    fs::rename(&outside, library.path("../unmounted")).unwrap();
    let scan = library.scan(&known);
    assert_eq!((scan.missing.len(), scan.errors.len()), (0, 1));
    assert_eq!(scan.errors[0].label, "linked");
}

#[test]
fn accents_are_the_same_composed_or_not() {
    let (composed, decomposed) = ("Am\u{e9}lie/Am\u{e9}lie.mkv", "Ame\u{301}lie/Ame\u{301}lie.mkv");
    let library = Library::new(LibraryKind::Movies, &[decomposed, "Ame\u{301}lie/Am\u{e9}lie-poster.jpg"]);
    let scan = library.scan(&[]);
    assert_eq!((scan.movies.len(), scan.movies[0].files.len()), (1, 2));
    assert_eq!(scan.movies[0].parsed.title, "Am\u{e9}lie");
    let mut known = remember(&scan);
    let video = known.iter_mut().find(|file| file.path == Path::new(decomposed)).unwrap();
    video.path = composed.into();
    let id = video.id;
    let scan = library.scan(&known);
    assert_eq!(scan.missing, []);
    assert_eq!(scan.movies[0].files[0].change, FileChange::Changed(id));
}

#[test]
fn progress_counts_and_cancel_stops() {
    let library = library();
    let request = ScanRequest {
        kind: LibraryKind::Movies,
        root: &library.root,
        known: &[],
        folders: &[],
        bad_words: &[],
        skipped_folders: &[],
        only: None,
    };
    let (cancel, folders, files) = (AtomicBool::new(false), AtomicU32::new(0), AtomicU32::new(0));
    scan_root(&request, &cancel, &|progress| {
        folders.fetch_max(progress.folders, Ordering::Relaxed);
        files.fetch_max(progress.files, Ordering::Relaxed);
    })
    .unwrap();
    assert_eq!((folders.into_inner(), files.into_inner()), (3, 5));

    let result = scan_root(&request, &cancel, &|_| cancel.store(true, Ordering::Relaxed));
    assert_eq!(result, Err(ScanError::Cancelled));
}

/// Which folders are read, and that all others stay as they are.
#[test]
fn a_scan_of_a_folder_reads_only_what_belongs_to_it() {
    let files =
        ["Heat CD1/a.cd1.mkv", "Drama/Up/up.mkv", "Drama/Big Fish/fish.mkv", "Alien/Subs/alien.srt", "Alien/alien.mkv"];
    let library = Library::new(LibraryKind::Movies, &files);
    let known = remember(&library.scan(&[]));
    library.write("Heat CD2/a.cd2.mkv", "new");
    library.write("New/new.mkv", "new");
    fs::remove_file(library.path("Drama/Big Fish/fish.mkv")).unwrap();
    let read = |folder: &str| {
        let folders = [PathBuf::from(folder)];
        let request = ScanRequest {
            kind: LibraryKind::Movies,
            root: &library.root,
            known: &known,
            folders: &[],
            bad_words: &[],
            skipped_folders: &[],
            only: Some(Only { folders: &folders, unassigned: &[] }),
        };
        let read = Mutex::new(BTreeSet::new());
        let scan = scan_root(&request, &AtomicBool::new(false), &|progress| {
            read.lock().unwrap().insert(progress.current.to_str().unwrap().to_owned());
        });
        let scan = scan.unwrap();
        let folders =
            scan.movies.into_iter().map(|movie| movie.folder.to_str().unwrap().to_owned()).collect::<Vec<_>>();
        (read.into_inner().unwrap().into_iter().collect::<Vec<_>>().join(", "), folders, scan.missing.len())
    };
    let none = Vec::<String>::new;
    assert_eq!(read("Drama/Up"), (", Drama, Drama/Up".to_owned(), none(), 0));
    assert_eq!(read("Alien"), (", Alien, Alien/Subs".to_owned(), none(), 0));
    assert_eq!(read(""), (String::new(), none(), 0));
    assert_eq!(read("Heat CD1"), (", Heat CD1, Heat CD2".to_owned(), vec!["Heat CD1".to_owned()], 0));
    assert_eq!(read("Drama"), (", Drama, Drama/Big Fish, Drama/Up".to_owned(), none(), 1));
}

#[test]
fn skipped_folders_are_not_read() {
    let library = Library::new(LibraryKind::Movies, &["Heat (1995)/heat.mkv", "Old/Backup/Alien (1979)/alien.mkv"]);
    let request = ScanRequest {
        kind: LibraryKind::Movies,
        root: &library.root,
        known: &[],
        folders: &[],
        bad_words: &[],
        skipped_folders: &["backup".to_owned()],
        only: None,
    };
    let scan = scan_root(&request, &AtomicBool::new(false), &|_| {}).unwrap();
    assert_eq!(movies(&scan), [("Heat", vec!["heat.mkv"])]);
}

#[test]
fn single_paths_tell_whether_a_scan_is_worth_it() {
    let library = library();
    let known = remember(&library.scan(&[]));
    let skipped = ["Samples".to_owned()];
    let has_changes = |path: &str| {
        let request = ScanRequest {
            kind: LibraryKind::Movies,
            root: &library.root,
            known: &known,
            folders: &[],
            bad_words: &[],
            skipped_folders: &skipped,
            only: None,
        };
        mm_scan::has_changes(&request, &[], [&PathBuf::from(path)], &AtomicBool::new(false))
    };
    for known in ["Heat (1995)", "Heat (1995)/Heat.nfo", "Up (2009)", "Up (2009)/VIDEO_TS", "never/there.mkv"] {
        assert!(!has_changes(known), "{known}");
    }

    library.write("Samples/a.mkv", "");
    library.write("Alien/@eaDir/a.mkv", "");
    for left_out in ["Samples", "Samples/a.mkv", "Alien/@eaDir", "Alien"] {
        assert!(!has_changes(left_out), "{left_out}");
    }

    library.write("Heat (1995)/extra/new.mkv", "");
    library.write("Up (2009)/VIDEO_TS/VTS_01_1.VOB", "new");
    fs::remove_file(library.path("loose.nfo")).unwrap();
    for changed in ["Heat (1995)", "Heat (1995)/extra/new.mkv", "Up (2009)/VIDEO_TS/VTS_01_1.VOB", "loose.nfo"] {
        assert!(has_changes(changed), "{changed}");
    }

    // The folder is there again, without one of its files.
    fs::remove_dir_all(library.path("Heat (1995)")).unwrap();
    library.write("Heat (1995)/Heat.mkv", "");
    assert!(has_changes("Heat (1995)"));
}

#[test]
fn files_a_scan_has_no_use_for_are_no_change() {
    let library = library();
    library.write("Heat (1995)/old.log", "");
    let known = remember(&library.scan(&[]));
    let has_changes = |path: &str| {
        let request = ScanRequest {
            kind: LibraryKind::Movies,
            root: &library.root,
            known: &known,
            folders: &[],
            bad_words: &[],
            skipped_folders: &[],
            only: None,
        };
        mm_scan::has_changes(&request, &[], [&PathBuf::from(path)], &AtomicBool::new(false))
    };
    for useless in ["Heat (1995)/sync.log", "Heat (1995)/old.log", "New (2020)/New.mkv.part"] {
        library.write(useless, "more");
        assert!(!has_changes(useless), "{useless}");
        assert!(!has_changes(useless.split('/').next().unwrap()), "the folder of {useless}");
    }

    fs::rename(library.path("New (2020)/New.mkv.part"), library.path("New (2020)/New.mkv")).unwrap();
    for changed in ["New (2020)", "New (2020)/New.mkv"] {
        assert!(has_changes(changed), "{changed}");
    }
    for useful in ["Heat.en.srt", "Heat-any.jpg", "theme.mp3", "Heat.trailer.mov", "tmmignore"] {
        library.write(&format!("Heat (1995)/{useful}"), "");
        assert!(has_changes(&format!("Heat (1995)/{useful}")), "{useful}");
    }
    fs::remove_file(library.path("Heat (1995)/old.log")).unwrap();
    assert!(has_changes("Heat (1995)/old.log"), "the library shows it");
}

#[test]
fn unassigned_videos_count_when_they_are_gone() {
    let library = Library::new(LibraryKind::Tv, &["new/a.mkv", "loose.mkv"]);
    let unassigned = ["new/a.mkv", "loose.mkv"].map(PathBuf::from);
    let has_changes = |path: &str| {
        let request = ScanRequest {
            kind: LibraryKind::Tv,
            root: &library.root,
            known: &[],
            folders: &[],
            bad_words: &[],
            skipped_folders: &[],
            only: None,
        };
        mm_scan::has_changes(&request, &unassigned, [&PathBuf::from(path)], &AtomicBool::new(false))
    };
    assert_eq!(["loose.mkv", "new", "new/a.mkv"].map(has_changes), [false; 3]);
    fs::remove_file(library.path("new/a.mkv")).unwrap();
    fs::remove_file(library.path("loose.mkv")).unwrap();
    assert_eq!(["loose.mkv", "new", "new/a.mkv"].map(has_changes), [true; 3]);
    fs::remove_dir(library.path("new")).unwrap();
    assert!(has_changes("new"));
}

#[test]
#[cfg_attr(debug_assertions, ignore = "measures the release build")]
fn many_deleted_files_are_compared_quickly() {
    let library = Library::new(LibraryKind::Movies, &[]);
    let file = |number: u32| PathBuf::from(format!("Film {number}/film.mkv"));
    let known: Vec<_> = (0..25_000)
        .map(|number| KnownFile {
            id: MediaFileId(i64::from(number)),
            root_id: library.root.id,
            path: file(number),
            role: mm_domain::files::FileRole::Video,
            size: 0,
            modified: Timestamp(0),
            missing: false,
            owners: Vec::new(),
        })
        .collect();
    let gone: Vec<_> = (30_000..32_000).map(file).collect();
    let request = ScanRequest {
        kind: LibraryKind::Movies,
        root: &library.root,
        known: &known,
        folders: &[],
        bad_words: &[],
        skipped_folders: &[],
        only: None,
    };
    let start = Instant::now();
    assert!(!mm_scan::has_changes(&request, &[], &gone, &AtomicBool::new(false)));
    let elapsed = start.elapsed();
    assert!(elapsed < Duration::from_millis(300), "{elapsed:?}");
}

#[test]
fn hidden_files_are_noise() {
    for noise in [".DS_Store", "Heat/.mm-write-a1b2c3.tmp", ".Trashes/501/Heat.mkv", "@eaDir/Heat.mkv"] {
        assert!(mm_scan::is_noise(Path::new(noise), LibraryKind::Movies), "{noise}");
    }
    assert!(!mm_scan::is_noise(Path::new("Heat (1995)/Heat.mkv"), LibraryKind::Movies));
}
