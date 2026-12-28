//! Scans of movie libraries.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::fs;

use common::{Fixture, fixture, wait};
use mm_app::AppEvent;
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
fn vanished_movies_stay_and_come_back() {
    let (fixture, library) = scanned(&[("Heat (1995)/heat.mkv", "a video"), ("Alien (1979)/alien.mkv", "another")]);
    let before = fixture.movies(library);
    fs::rename(fixture.path("Movies/Heat (1995)"), fixture.path("away")).unwrap();
    fixture.scan(library);
    let gone = |fixture: &Fixture| {
        fixture
            .movies(library)
            .iter()
            .map(|movie| movie.attention.contains(&AttentionFlag::MissingVideo))
            .collect::<Vec<_>>()
    };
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
