//! Trailers through a `yt-dlp` that only pretends.
#![cfg(unix)]
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use common::world::{id, movie, show};
use common::{Fixture, movies_in, scrape, wait};
use mm_app::{Error, FileChangeKind, Files, Retry, ScrapeOptions, WritePreview};
use mm_domain::commands::UserCommand;
use mm_domain::files::FileRole;
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::{ErrorCode, JobKind, JobState};
use mm_domain::library::LibraryKind;
use mm_domain::metadata::{Provider, Trailer};

const FIRST: &str = "https://www.youtube.com/watch?v=aaaaaaaaaaa";
const SECOND: &str = "https://www.youtube.com/watch?v=bbbbbbbbbbb";
const TRAILER: &str = "Movies/Heat (1995)/Heat-trailer.mp4";

fn trailer(url: &str) -> Trailer {
    Trailer { name: "Trailer".to_owned(), url: url.to_owned() }
}

/// What the script makes of a link: an MP4 file that ends with it.
fn video(link: &str) -> String {
    format!("0000ftypmp42{link}")
}

/// It notes each run, and waits as long as a file `hold` is there.
fn install(fixture: &Fixture, more: &str) {
    let folder = fixture.folder.path().display();
    let script = format!(
        "#!/bin/sh\nfor link in \"$@\"; do :; done\necho \"$link\" >> '{folder}/runs'\n\
         while [ -e '{folder}/hold' ]; do sleep 0.01; done\n{more}\nprintf '0000ftypmp42%s' \"$link\" > trailer.mp4\n"
    );
    fixture.write("yt-dlp", &script);
    let path = fixture.path("yt-dlp");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    fixture.change_all_settings(|settings| settings.trailers.ytdlp_path = Some(path));
}

fn runs(fixture: &Fixture) -> usize {
    fs::read_to_string(fixture.path("runs")).map_or(0, |runs| runs.lines().count())
}

/// "Heat" with two trailers and a link that no program may get.
fn heat(files: &[(&str, &str)]) -> (Fixture, LibraryId, ItemRef) {
    let (fixture, library) = movies_in(files);
    let mut heat = movie("949", "Heat", 1995);
    heat.artwork.clear();
    heat.metadata.trailers = ["file:///etc/passwd", FIRST, SECOND].map(trailer).into();
    fixture.world.add_movie(heat);
    scrape(&fixture, library, "Heat");
    let item = ItemRef::Movie(fixture.movie(library, "Heat").id);
    (fixture, library, item)
}

#[test]
fn a_title_without_a_trailer_gets_the_best_one_that_works() {
    let (fixture, library, item) = heat(&[("Heat (1995)/Heat.mkv", "video"), ("Up (2009)/Up.mkv", "video")]);
    install(&fixture, "case \"$link\" in *aaa) echo 'Video unavailable' >&2; exit 1;; esac");
    let up = ItemRef::Movie(fixture.movie(library, "Up").id);

    let job = fixture.app.start_trailers(library, vec![item, up]);

    assert_eq!(fixture.finish(job), [("Up".to_owned(), ErrorCode::NoTrailer)]);
    assert_eq!(fixture.app.retry_of(job), Some(Retry::Trailers(1)));
    assert_eq!(fixture.read(TRAILER), video(SECOND));
    let known = fixture.movie(library, "Heat");
    assert!(known.files.iter().any(|file| file.role == FileRole::Trailer && file.size == video(SECOND).len() as u64));
    fixture.scan(library);
    assert_eq!(fixture.movie(library, "Heat"), known, "a scan sees the same");

    let before = runs(&fixture);
    assert_eq!(fixture.finish(fixture.app.start_trailers(library, vec![item])), []);
    assert_eq!(runs(&fixture), before, "nothing is missing any more");
}

#[test]
fn a_trailer_that_the_library_does_not_know_stays_too() {
    let (fixture, library, item) = heat(&[("Heat (1995)/Heat.mkv", "video")]);
    install(&fixture, "");
    fixture.write(TRAILER, "mine");
    assert_eq!(fixture.finish(fixture.app.start_trailers(library, vec![item])), []);
    assert_eq!((fixture.read(TRAILER).as_str(), runs(&fixture)), ("mine", 0));
}

#[test]
fn one_that_comes_during_the_download_stays() {
    let (fixture, library, item) = heat(&[("Heat (1995)/Heat.mkv", "video")]);
    install(&fixture, "");
    fixture.write("hold", "");
    let job = fixture.app.start_trailers(library, vec![item]);
    while runs(&fixture) == 0 {
        std::thread::yield_now();
    }
    fixture.write(TRAILER, "mine");
    fs::remove_file(fixture.path("hold")).unwrap();
    assert_eq!(fixture.finish(job), [("Heat".to_owned(), ErrorCode::Changed)]);
    assert_eq!(fixture.read(TRAILER), "mine");
}

#[test]
fn a_download_does_not_hold_up_a_rename_and_follows_it() {
    let (fixture, library, item) = heat(&[("Heat.1995/Heat.1995.mkv", "video")]);
    install(&fixture, "");
    fixture.write("hold", "");
    let job = fixture.app.start_trailers(library, vec![item]);
    while runs(&fixture) == 0 {
        std::thread::yield_now();
    }
    let plan = wait(fixture.app.preview_rename(library, vec![item])).unwrap();
    assert_eq!(fixture.end_of(fixture.app.start_rename(library, plan)), JobState::Done);
    let folder = fixture.movie(library, "Heat").folder;
    assert_ne!(folder, std::path::Path::new("Heat.1995"));

    fs::remove_file(fixture.path("hold")).unwrap();
    assert_eq!(fixture.finish(job), []);
    let files = fixture.files(&format!("Movies/{}", folder.display()));
    assert_eq!(files.iter().filter(|file| file.ends_with("-trailer.mp4")).count(), 1, "{files:?}");
    assert!(!fixture.path("Movies/Heat.1995").exists());
}

#[test]
fn a_title_that_vanished_during_the_download_is_reported() {
    let (fixture, library, item) = heat(&[("Heat (1995)/Heat.mkv", "video"), ("Up (2009)/Up.mkv", "video")]);
    install(&fixture, "");
    fixture.write("hold", "");
    let up = ItemRef::Movie(fixture.movie(library, "Up").id);
    let job = fixture.app.start_trailers(library, vec![item, up]);
    while runs(&fixture) == 0 {
        std::thread::yield_now();
    }
    fixture.store().remove_items(&[item, up]).unwrap();
    fs::remove_file(fixture.path("hold")).unwrap();
    let gone = |title: &str| (title.to_owned(), ErrorCode::NotFound);
    assert_eq!(fixture.finish(job), [gone("Heat"), gone("Up")]);
    assert!(!fixture.path(TRAILER).exists());
}

#[test]
fn a_picked_trailer_replaces_the_old_one_as_shown() {
    let (fixture, library, item) = heat(&[("Heat (1995)/Heat.mkv", "video"), ("Heat (1995)/Heat-trailer.mkv", "old")]);
    install(&fixture, "");
    let links = wait(fixture.app.trailers(item)).unwrap();
    assert_eq!(links, [FIRST, SECOND].map(trailer));

    let preview = WritePreview::default();
    wait(fixture.app.preview_trailer(item, preview.clone())).unwrap();
    let shown: Vec<_> =
        preview.changes().into_iter().map(|change| (change.path, change.kind, change.is_later)).collect();
    let path = |name: &str| std::path::Path::new("Heat (1995)").join(name);
    let expected = [
        (path("Heat-trailer.mp4"), FileChangeKind::New, true),
        (path("Heat-trailer.mkv"), FileChangeKind::Trashed, false),
    ];
    assert_eq!((shown, runs(&fixture)), (expected.into(), 0));

    let job = fixture.app.start_trailer(library, item, links[1].clone(), Files::Shown(preview.clone()));
    assert_eq!(fixture.finish(job), []);
    assert_eq!((fixture.read(TRAILER), fixture.world.trash()), (video(SECOND), vec!["Heat-trailer.mkv".to_owned()]));

    // The preview is of the time before.
    let again = fixture.app.start_trailer(library, item, links[0].clone(), Files::Shown(preview));
    assert_eq!(fixture.finish(again), [("Heat".to_owned(), ErrorCode::Changed)]);
    assert_eq!(fixture.read(TRAILER), video(SECOND));
}

#[test]
fn without_the_program_the_job_says_so() {
    let (fixture, library, item) = heat(&[("Heat (1995)/Heat.mkv", "video")]);
    let job = fixture.app.start_trailers(library, vec![item]);
    assert_eq!(fixture.end_of(job), JobState::Failed);
    assert_eq!(fixture.app.job_errors(job)[0].code, ErrorCode::YtDlpMissing);
}

#[test]
fn a_cancel_leaves_nothing_behind() {
    let (fixture, library, item) = heat(&[("Heat (1995)/Heat.mkv", "video")]);
    install(&fixture, "");
    fixture.write("hold", "");
    let before = fixture.files("Movies");
    let job = fixture.app.start_trailers(library, vec![item]);
    while runs(&fixture) == 0 {
        std::thread::yield_now();
    }
    fixture.app.cancel_job(job);
    assert_eq!(fixture.end_of(job), JobState::Cancelled);
    assert_eq!(fixture.files("Movies"), before);
}

#[test]
fn a_match_brings_the_trailer_only_when_wanted_and_when_files_may_change() {
    let (fixture, library, item) = heat(&[("Heat (1995)/Heat.mkv", "video")]);
    install(&fixture, "");
    let has_job = || fixture.app.jobs().iter().any(|job| job.progress.kind == JobKind::Trailers);
    scrape(&fixture, library, "Heat");
    assert!(!has_job(), "off until the user wants it");

    let after_match =
        UserCommand { program: "/usr/bin/true".into(), after_match: true, is_allowed: true, ..UserCommand::default() };
    fixture.change_all_settings(|settings| {
        settings.trailers.after_match = true;
        settings.commands = vec![after_match];
    });
    let options = ScrapeOptions::default();
    fixture.finish(fixture.app.start_scrape(library, vec![item], options.clone(), Files::AppOnly));
    assert!(!has_job());

    let preview = WritePreview::default();
    let files = Files::Preview(preview.clone());
    wait(fixture.app.apply_match(item, id(Provider::Tmdb, "949"), options.clone(), files)).unwrap();
    assert!(preview.changes().iter().any(|change| change.path.ends_with("Heat-trailer.mp4") && change.is_later));

    wait(fixture.app.apply_match(item, id(Provider::Tmdb, "949"), options, Files::Shown(preview))).unwrap();
    let job = fixture.app.jobs().iter().find(|job| job.progress.kind == JobKind::Trailers).unwrap().progress.id;
    assert_eq!(fixture.finish(job), []);
    assert_eq!(fixture.read(TRAILER), video(FIRST));
    let command = fixture.app.jobs().iter().find(|job| job.progress.kind == JobKind::Command).unwrap().progress.id;
    assert_eq!(fixture.finish(command), []);

    scrape(&fixture, library, "Heat");
    let jobs = fixture.app.jobs().into_iter().filter(|job| job.progress.kind == JobKind::Trailers).count();
    assert_eq!(jobs, 1, "it is there now");
}

#[test]
fn a_show_has_one_trailer_and_its_parts_have_none() {
    let fixture = common::fixture().with_key();
    install(&fixture, "");
    fixture.write("Series/Dark (2017)/Season 01/Dark - S01E01.mkv", "video");
    let library = fixture.add_library("Series", LibraryKind::Tv);
    fixture.scan(library);
    let mut dark = show(id(Provider::Tmdb, "70523"), "Dark", 2017, &[(1, 1, "Secrets")]);
    dark.metadata.trailers = vec![trailer(FIRST)];
    fixture.world.add_tmdb_show(dark);
    let show = wait(fixture.app.shows(Some(library))).unwrap()[0].id;
    let scrape = fixture.app.start_scrape(library, vec![ItemRef::Show(show)], ScrapeOptions::default(), Files::AppOnly);
    assert_eq!(fixture.finish(scrape), []);
    let episode = ItemRef::Episode(wait(fixture.app.episodes(show)).unwrap()[0].id);

    assert_eq!(fixture.finish(fixture.app.start_trailers(library, vec![episode])), []);
    assert!(matches!(wait(fixture.app.trailers(episode)), Err(Error::NotFound)));
    assert_eq!(runs(&fixture), 0);

    assert_eq!(fixture.finish(fixture.app.start_trailers(library, vec![ItemRef::Show(show)])), []);
    assert_eq!(fixture.read("Series/Dark (2017)/tvshow-trailer.mp4"), video(FIRST));
}

#[test]
fn a_rename_takes_trailers_and_subtitles_along() {
    let (fixture, library, item) = heat(&[
        ("Heat.1995/Heat.1995.mkv", "video"),
        ("Heat.1995/Heat.1995.de.forced.srt", "text"),
        ("Heat.1995/Heat.1995.en.sdh.srt", "text"),
    ]);
    install(&fixture, "");
    fixture.change_profile(|profile| "${title} (${year})".clone_into(&mut profile.templates.movie_file));
    assert_eq!(fixture.finish(fixture.app.start_trailers(library, vec![item])), []);
    assert_eq!(fixture.read("Movies/Heat.1995/Heat.1995-trailer.mp4"), video(FIRST));

    let plan = wait(fixture.app.preview_rename(library, vec![item])).unwrap();
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);

    let files = fixture.files("Movies/Heat (1995)");
    for ending in ["-trailer.mp4", ".de.forced.srt", ".en.sdh.srt", ".mkv"] {
        assert!(files.contains(&format!("Heat (1995){ending}")), "{ending} in {files:?}");
    }
}
