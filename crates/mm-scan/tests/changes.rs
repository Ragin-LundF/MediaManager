//! Rescans: what changed, what is gone, and what is only out of reach.

mod common;

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use common::{Library, all_files, id_of, movies, remember};
use mm_domain::jobs::ErrorCode;
use mm_domain::library::LibraryKind;
use mm_scan::{FileChange, RootScan, ScanError, ScanRequest, scan_root};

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
        bad_words: &[],
        skipped_folders: &[],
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

#[test]
fn skipped_folders_are_not_read() {
    let library = Library::new(LibraryKind::Movies, &["Heat (1995)/heat.mkv", "Old/Backup/Alien (1979)/alien.mkv"]);
    let request = ScanRequest {
        kind: LibraryKind::Movies,
        root: &library.root,
        known: &[],
        bad_words: &[],
        skipped_folders: &["backup".to_owned()],
    };
    let scan = scan_root(&request, &AtomicBool::new(false), &|_| {}).unwrap();
    assert_eq!(movies(&scan), [("Heat", vec!["heat.mkv"])]);
}
