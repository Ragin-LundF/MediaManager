//! Scans of movie libraries.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::fs;

use common::{Fixture, fixture, wait};
use mm_app::{AppEvent, ScanFolder};
use mm_domain::artwork::ArtworkKind;
use mm_domain::files::FileRole;
use mm_domain::ids::LibraryId;
use mm_domain::jobs::{ErrorCode, JobKind, JobState};
use mm_domain::library::LibraryKind;
use mm_domain::locks::LockableField;
use mm_domain::movies::Movie;
use mm_domain::rows::AttentionFlag;

fn nfo(title: &str, more: &str) -> String {
    format!("<movie><title>{title}</title>{more}</movie>")
}

fn only_movie(fixture: &Fixture, library: LibraryId) -> Movie {
    let rows = fixture.movies(library);
    assert_eq!(rows.len(), 1, "{rows:?}");
    wait(fixture.app.movie(rows[0].id)).unwrap().unwrap()
}

/// A library with one movie, scanned.
fn scanned(files: &[(&str, &str)]) -> (Fixture, LibraryId) {
    let fixture = fixture();
    for (path, content) in files {
        fixture.write(&format!("Movies/{path}"), content);
    }
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    assert_eq!(fixture.scan(library).0, JobState::Done);
    (fixture, library)
}

#[test]
fn each_library_shows_its_own_movies_and_the_nfo_wins_over_the_name() {
    let (fixture, movies) = scanned(&[
        ("Heat (1995)/Heat (1995) Uncut.mkv", "video"),
        ("Heat (1995)/Heat (1995) Uncut.nfo", &nfo("Heat - Fight", "<year>1996</year><watched>true</watched>")),
        ("Heat (1995)/poster.jpg", "image"),
        ("Heat (1995)/Heat (1995) Uncut.de.srt", "text"),
    ]);
    fixture.write("Kids/Bambi (1942)/bambi.mkv", "x");
    let kids = fixture.add_library("Kids", LibraryKind::Movies);
    fixture.scan(kids);
    assert_eq!(fixture.titles(kids), ["Bambi"]);

    let movie = only_movie(&fixture, movies);
    assert_eq!((movie.metadata.title.as_str(), movie.metadata.year), ("Heat - Fight", Some(1996)));
    assert_eq!(movie.edition.unwrap().as_str(), "Uncut");
    assert_eq!(movie.original_filename.as_deref(), Some("Heat (1995) Uncut.mkv"));
    assert!(movie.user.watched);
    assert_eq!(movie.files.len(), 4);
    let flags = &fixture.movies(movies)[0].attention;
    assert!(flags.contains(&AttentionFlag::MissingFanart) && !flags.contains(&AttentionFlag::MissingPoster));
}

#[test]
fn a_rescan_keeps_what_the_user_and_the_providers_did() {
    let (fixture, library) = scanned(&[("Heat (1995)/heat.mkv", "video"), ("Heat (1995)/heat.nfo", &nfo("Heat", ""))]);
    let mut movie = only_movie(&fixture, library);
    movie.metadata.title = "Mine".to_owned();
    movie.metadata.plot = Some("Scraped".to_owned());
    movie.user.rating = Some(9.0);
    movie.locked.fields.insert(LockableField::Title);
    fixture.store().save_movies(std::slice::from_ref(&movie)).unwrap();

    // Another file in the folder is no reason to read the NFO again.
    fixture.write("Movies/Heat (1995)/fanart.jpg", "image");
    fixture.scan(library);
    let after = only_movie(&fixture, library);
    assert_eq!((&after.metadata, &after.user, after.files.len()), (&movie.metadata, &movie.user, 3));

    // A changed one is read, but not into locked fields.
    fixture
        .write("Movies/Heat (1995)/heat.nfo", &nfo("Theirs", "<plot>Changed outside</plot><userrating>1</userrating>"));
    fixture.scan(library);
    let after = only_movie(&fixture, library);
    assert_eq!((after.metadata.title.as_str(), after.metadata.plot.as_deref()), ("Mine", Some("Changed outside")));
    assert_eq!(after.user.rating, Some(9.0));
}

#[test]
fn a_movie_renamed_or_moved_outside_the_app_stays_the_same_item() {
    let (fixture, library) = scanned(&[("Heat/heat.mkv", "some video"), ("Heat/heat.nfo", &nfo("Heat", ""))]);
    let mut movie = only_movie(&fixture, library);
    movie.metadata.plot = Some("Mine".to_owned());
    fixture.store().save_movies(std::slice::from_ref(&movie)).unwrap();

    fs::rename(fixture.path("Movies/Heat/heat.mkv"), fixture.path("Movies/Heat/Heat (1995).mkv")).unwrap();
    fs::rename(fixture.path("Movies/Heat/heat.nfo"), fixture.path("Movies/Heat/Heat (1995).nfo")).unwrap();
    fs::rename(fixture.path("Movies/Heat"), fixture.path("Movies/Heat (1995)")).unwrap();
    fixture.scan(library);

    let after = only_movie(&fixture, library);
    assert_eq!((after.id, &after.metadata), (movie.id, &movie.metadata));
    assert_eq!(after.folder.to_str(), Some("Heat (1995)"));
    assert!(after.files.len() == 2 && after.files.iter().all(|file| !file.missing), "{:?}", after.files);
}

#[test]
fn a_better_file_with_another_name_replaces_the_old_one_and_its_images() {
    let (fixture, library) = scanned(&[
        ("Crime/Heat [1995].avi", "old"),
        ("Crime/Heat [1995]-poster.jpg", "old image"),
        ("Crime/Heat [1995].nfo", &nfo("Heat", "")),
        ("Crime/Ran [1985].avi", "other"),
        ("Crime/Up [2009].avi", "third"),
    ]);
    let old = fixture.movie(library, "Heat");
    for ending in [".avi", "-poster.jpg", ".nfo"] {
        fs::remove_file(fixture.path(&format!("Movies/Crime/Heat [1995]{ending}"))).unwrap();
    }
    fs::remove_file(fixture.path("Movies/Crime/Up [2009].avi")).unwrap();
    fixture.write("Movies/Crime/Heat [1995 1080p].mkv", "much better");
    // As Jellyfin names them.
    for ending in ["-poster.jpg", "-backdrop.jpg", "-landscape.jpg", "-logo.png"] {
        fixture.write(&format!("Movies/Crime/Heat [1995 1080p]{ending}"), "image");
    }
    fixture.write("Movies/Crime/Ran [1985 1080p].mkv", "a second version");
    fixture.write("Movies/Crime/Up [2010].mkv", "another movie");
    fixture.scan(library);

    let new = fixture.movie(library, "Heat");
    assert_eq!((new.id, &new.metadata), (old.id, &old.metadata));
    assert!(new.files.len() == 5 + 1 && new.files.iter().filter(|file| file.missing).count() == 1, "{:?}", new.files);
    let titles: Vec<_> = fixture.movies(library).into_iter().map(|movie| (movie.title, movie.year)).collect();
    let titles: Vec<_> = titles.iter().map(|(title, year)| (title.as_str(), year.unwrap_or_default())).collect();
    assert_eq!(titles, [("Heat", 1995), ("Ran", 1985), ("Up", 2009), ("Up", 2010)]);
}

#[test]
fn a_movie_without_files_joins_the_same_movie_with_other_ones() {
    let ids = |tmdb: u32| format!("<uniqueid type=\"tmdb\">{tmdb}</uniqueid>");
    let site = "<uniqueid type=\"website\">https://example.com</uniqueid>";
    let (fixture, library) = scanned(&[
        ("Crime/Heat [1995].avi", "old"),
        ("Crime/Heat [1995].nfo", &nfo("Heat", &ids(949))),
        ("Crime/Ran [1985].avi", "other"),
        ("Crime/Ran [1985].nfo", &nfo("Ran", &format!("{}{site}", ids(11645)))),
    ]);
    let mut old = fixture.movie(library, "Heat");
    old.metadata.plot = Some("Mine".to_owned());
    old.locked.fields.insert(LockableField::Plot);
    old.user.note = Some("Lent to Kim".to_owned());
    fixture.store().save_movies(&[old]).unwrap();

    // The new one is there first, so both are in the library.
    fixture.write("Movies/Pacino/Heat - Director [1080p].mkv", "much better");
    let better = nfo("Heat", &format!("<plot>Theirs</plot><tagline>New</tagline>{}", ids(949)));
    fixture.write("Movies/Pacino/Heat - Director [1080p].nfo", &better);
    // The same website is no sign, and neither is a drive that is away.
    fixture.write("Movies/Kurosawa/Kagemusha.mkv", "another");
    fixture.write("Movies/Kurosawa/Kagemusha.nfo", &nfo("Kagemusha", &format!("{}{site}", ids(11953))));
    fixture.scan(library);
    assert_eq!(fixture.movies(library).len(), 4);
    fs::rename(fixture.path("Movies"), fixture.path("away")).unwrap();
    fixture.scan(library);
    assert_eq!(fixture.movies(library).len(), 4);
    fs::rename(fixture.path("away"), fixture.path("Movies")).unwrap();

    fs::remove_file(fixture.path("Movies/Crime/Heat [1995].avi")).unwrap();
    fs::remove_file(fixture.path("Movies/Crime/Heat [1995].nfo")).unwrap();
    fs::remove_file(fixture.path("Movies/Crime/Ran [1985].avi")).unwrap();
    fixture.scan(library);
    let titles: Vec<_> = fixture.movies(library).into_iter().map(|movie| movie.title).collect();
    assert_eq!(titles, ["Heat", "Kagemusha", "Ran"]);
    let heat = fixture.movie(library, "Heat");
    assert_eq!((heat.metadata.plot.as_deref(), heat.metadata.tagline.as_deref()), (Some("Mine"), Some("New")));
    assert_eq!(heat.user.note.as_deref(), Some("Lent to Kim"));
    assert!(heat.files.len() == 2 && heat.files.iter().all(|file| !file.missing), "{:?}", heat.files);
}

#[test]
fn of_two_copies_the_one_that_stays_keeps_what_the_user_did_with_it() {
    let info = nfo("Heat", "<uniqueid type=\"tmdb\">949</uniqueid><plot>Read</plot>");
    let (fixture, library) = scanned(&[
        ("A/Heat [1995].avi", "old"),
        ("A/Heat [1995].nfo", &info),
        ("A/Ran [1985].avi", "other"),
        ("B/Heat [1995].mkv", "better"),
        ("B/Heat [1995].nfo", &info),
    ]);
    let id_in = |folder: &str| {
        fixture.movies(library).iter().find(|row| row.home.folder == *folder && row.title == "Heat").map(|row| row.id)
    };
    let movie = |folder: &str| wait(fixture.app.movie(id_in(folder).unwrap())).unwrap().unwrap();
    let (mut old, mut new) = (movie("A"), movie("B"));
    for (movie, word, rating) in [(&mut old, "old", 3.), (&mut new, "new", 9.)] {
        movie.metadata.plot = Some(word.to_owned());
        movie.locked.fields.insert(LockableField::Plot);
        movie.user.note = Some(word.to_owned());
        movie.user.rating = Some(rating);
    }
    old.metadata.tagline = Some("old".to_owned());
    old.locked.fields.insert(LockableField::Tagline);
    fixture.store().save_movies(&[old, new.clone()]).unwrap();

    fs::rename(fixture.path("Movies/A/Heat [1995].avi"), fixture.path("Heat.avi")).unwrap();
    let folder = ScanFolder { path: fixture.path("Movies/A"), is_loose: false };
    fixture.end_of(fixture.app.start_folder_scan(library, vec![folder]));
    assert!(id_in("A").is_some(), "it can be in a folder that was not scanned");
    fixture.scan(library);
    assert_eq!(id_in("A"), None);
    let kept = movie("B");
    let text = |text: &Option<String>| text.clone().unwrap_or_default();
    assert_eq!((kept.id, kept.user.rating), (new.id, new.user.rating));
    assert_eq!([&kept.metadata.plot, &kept.metadata.tagline, &kept.user.note].map(text), ["new", "old", "new\n\nold"]);
}

#[test]
fn a_movie_with_a_disc_left_or_of_another_edition_or_on_an_unmounted_drive_stays() {
    let info = |title: &str, id: u32| nfo(title, &format!("<uniqueid type=\"tmdb\">{id}</uniqueid>"));
    let (fixture, library) = scanned(&[
        ("Heat (1995)/VIDEO_TS/VIDEO_TS.IFO", "disc"),
        ("Heat (1995)/movie.nfo", &info("Heat", 1)),
        ("Other/Heat (1995).avi", "a version"),
        ("Copies/Heat (1995).mkv", "copy"),
        ("Copies/Heat (1995).nfo", &info("Heat", 1)),
        ("Ran/Ran (1985) Uncut.avi", "uncut"),
        ("Ran/Ran (1985) Uncut.nfo", &info("Ran", 2)),
        ("Copies/Ran (1985).mkv", "normal"),
        ("Copies/Ran (1985).nfo", &info("Ran", 2)),
        ("Mounted/Up/up.mkv", "up"),
        ("Mounted/Up/up.nfo", &info("Up", 3)),
        ("Copies/Up (2009).mkv", "up again"),
        ("Copies/Up (2009).nfo", &info("Up", 3)),
    ]);
    let id_in = |folder: &str| {
        let rows = fixture.movies(library);
        rows.iter().find(|row| row.home.folder == *folder && row.title == "Heat").map(|row| row.id)
    };
    let disc = id_in("Heat (1995)").unwrap();
    fixture.finish(fixture.app.start_merge(library, disc, vec![id_in("Other").unwrap()]));
    let before = fixture.movies(library).len();
    assert_eq!(before, 6);
    fs::remove_file(fixture.path("Movies/Other/Heat (1995).avi")).unwrap();
    fs::remove_file(fixture.path("Movies/Ran/Ran (1985) Uncut.avi")).unwrap();
    fs::remove_dir_all(fixture.path("Movies/Mounted/Up")).unwrap();
    fixture.scan(library);
    let rows = fixture.movies(library);
    assert_eq!((rows.len(), rows.iter().filter(|row| row.gone).count()), (before, 2));
    assert!(rows.iter().any(|row| row.id == disc), "{rows:?}");
}

#[test]
fn vanished_movies_stay_and_come_back() {
    let (fixture, library) = scanned(&[("Heat (1995)/heat.mkv", "a video"), ("Alien (1979)/alien.mkv", "another")]);
    let before = fixture.movies(library);
    fs::rename(fixture.path("Movies/Heat (1995)"), fixture.path("away")).unwrap();
    fixture.scan(library);
    let gone = |fixture: &Fixture| fixture.movies(library).iter().map(|movie| movie.gone).collect::<Vec<_>>();
    assert_eq!(gone(&fixture), [false, true]);

    fs::rename(fixture.path("away"), fixture.path("Movies/Heat (1995)")).unwrap();
    fixture.scan(library);
    assert_eq!(fixture.movies(library), before);
}

#[test]
fn an_offline_root_changes_nothing() {
    let (fixture, library) = scanned(&[("Heat (1995)/heat.mkv", "x")]);
    let movie = only_movie(&fixture, library);
    fs::rename(fixture.path("Movies"), fixture.path("unplugged")).unwrap();
    while fixture.events.try_recv().is_ok() {}
    let (state, errors) = fixture.scan(library);
    assert_eq!((state, errors[0].1), (JobState::Done, ErrorCode::NotFound));
    assert_eq!(only_movie(&fixture, library), movie);
    assert_eq!(wait(fixture.app.offline_roots()).unwrap(), [movie.root_id].into());
    assert!(std::iter::from_fn(|| fixture.events.try_recv().ok()).any(|event| event == AppEvent::LibrariesChanged));

    fs::rename(fixture.path("unplugged"), fixture.path("Movies")).unwrap();
    fixture.scan(library);
    assert!(wait(fixture.app.offline_roots()).unwrap().is_empty());
}

#[test]
fn broken_nfos_are_reported_and_remembered() {
    let (fixture, library) = scanned(&[
        ("Alien (1979)/alien.mkv", "a"),
        ("Alien (1979)/alien.nfo", "<movie><title>Alien</title><plot>cut off"),
        ("Brazil (1985)/brazil.mkv", "b"),
        ("Brazil (1985)/brazil.nfo", "<tvshow><title>Wrong</title></tvshow>"),
        ("Casino (1995)/casino.mkv", "c"),
        ("Casino (1995)/casino.nfo", "~~ greetings of a release group ~~"),
        ("Dune (2021)/dune.mkv", "d"),
        ("Dune (2021)/dune.nfo", &nfo("Dune", "")),
    ]);
    assert_eq!(fixture.titles(library), ["Alien", "Brazil", "Casino", "Dune"]);
    let scan = fixture.app.jobs().iter().find(|job| job.progress.kind == JobKind::Scan).unwrap().progress.clone();
    let mut errors = fixture.app.job_errors(scan.id);
    errors.sort_by(|a, b| a.label.cmp(&b.label));
    let labels: Vec<_> = errors.iter().map(|error| (error.label.as_str(), error.code, error.item.is_some())).collect();
    let invalid = ErrorCode::InvalidData;
    assert_eq!(labels, [("Alien (1979)/alien.nfo", invalid, true), ("Brazil (1985)/brazil.nfo", invalid, true)]);

    let store = fixture.store();
    let is_damaged = |row: &mm_domain::rows::MovieRow| {
        let movie = store.movie(row.id).unwrap().unwrap();
        let nfo = movie.files.iter().find(|file| file.role == FileRole::Nfo).unwrap();
        store.is_file_damaged(nfo.id).unwrap()
    };
    assert_eq!(fixture.movies(library).iter().map(is_damaged).collect::<Vec<_>>(), [true, true, true, false]);

    // Repaired outside.
    fixture.write("Movies/Alien (1979)/alien.nfo", &nfo("Alien", "<plot>whole</plot>"));
    assert_eq!(fixture.scan(library).1, []);
    assert!(!is_damaged(&fixture.movies(library)[0]));
}

#[test]
fn movies_that_merge_or_split_keep_one_item_each() {
    let (fixture, library) = scanned(&[("Heat (1995)/Heat (1995) - 720p.mkv", "small")]);
    let first = only_movie(&fixture, library);
    fixture.write("Movies/Heat (1995)/Heat (1995) - 1080p.mkv", "large");
    fixture.scan(library);
    let both = only_movie(&fixture, library);
    assert_eq!((both.id, both.files.len()), (first.id, 2));

    // Two movies that turn out to be one, as after another version of the parser.
    let store = fixture.store();
    let mut half = both.clone();
    let mut other = Movie { id: mm_domain::ids::MovieId::NEW, files: vec![half.files.pop().unwrap()], ..both.clone() };
    other.files[0].id = mm_domain::ids::MediaFileId::NEW;
    store.save_movies(&[half, other]).unwrap();
    assert_eq!(fixture.movies(library).len(), 2);
    fixture.write("Movies/Heat (1995)/poster.jpg", "image");
    fixture.scan(library);
    assert_eq!(only_movie(&fixture, library).files.len(), 3);
}

#[test]
fn images_with_names_of_the_profile_are_known() {
    let (fixture, library) = scanned(&[("Heat (1995)/heat.mkv", "x")]);
    let mut settings = wait(fixture.app.settings()).unwrap();
    settings.default_profile.artwork_names.insert(ArtworkKind::Poster, vec!["<base>-front".to_owned()]);
    wait(fixture.app.save_settings(settings)).unwrap();
    fixture.write("Movies/Heat (1995)/heat-front.jpg", "image");
    fixture.scan(library);
    assert!(fixture.movies(library)[0].poster.is_some());
}

#[cfg(unix)]
#[test]
fn new_videos_are_probed_after_the_scan() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = fixture();
    fixture.write("Movies/Heat (1995)/heat.mkv", "x");
    fixture.write("Movies/Broken (2001)/broken.mkv", "x");
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    fixture.scan(library);
    let probe = || {
        let jobs = fixture.app.jobs();
        let probe = jobs.iter().rfind(|job| job.progress.kind == JobKind::Probe).unwrap().progress.clone();
        (
            probe.state,
            fixture.app.job_errors(probe.id).into_iter().map(|error| (error.label, error.code)).collect::<Vec<_>>(),
        )
    };
    assert_eq!(probe(), (JobState::Failed, vec![("ffprobe".to_owned(), ErrorCode::ToolMissing)]));

    let answer =
        r#"{"streams":[{"index":0,"codec_type":"video","codec_name":"hevc","width":1920,"height":1080}],"format":{}}"#;
    fixture.write("ffprobe", &format!("#!/bin/sh\ncase \"$*\" in *broken*) exit 1;; esac\necho '{answer}'\n"));
    fs::set_permissions(fixture.path("ffprobe"), fs::Permissions::from_mode(0o755)).unwrap();
    let mut settings = wait(fixture.app.settings()).unwrap();
    settings.scan.ffprobe_path = Some(fixture.path("ffprobe"));
    wait(fixture.app.save_settings(settings)).unwrap();
    fixture.scan(library);
    assert_eq!(probe(), (JobState::Done, vec![("broken.mkv".to_owned(), ErrorCode::InvalidData)]));
    assert_eq!(fixture.movies(library)[1].video_codec.as_deref(), Some("hevc"));
}
