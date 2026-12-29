//! Run: `cargo test --release -p mm-app --test performance -- --nocapture`
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

#[path = "../../mm-probe/tests/common/audio.rs"]
mod audio;
mod common;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::world::World;
use common::{Fixture, Secrets, fixture, library, wait};
use mm_app::{App, AppEvent, BulkChange, Files, ItemWork, WritePreview};
use mm_domain::ids::ItemRef;
use mm_domain::jobs::{JobKind, JobState};
use mm_domain::library::LibraryKind;

fn nfo(number: u32) -> String {
    let actors = "<actor><name>Some Actor</name><role>Some Role</role></actor>".repeat(30);
    format!(
        "<movie><title>Movie N{number}</title><year>2001</year><plot>{}</plot><genre>Drama</genre>
         <uniqueid type=\"tmdb\">{number}</uniqueid>{actors}</movie>",
        "A long and winding story. ".repeat(30)
    )
}

#[test]
#[cfg_attr(debug_assertions, ignore = "measures the release build")]
fn five_thousand_movies() {
    let fixture = fixture();
    for number in 0..5000 {
        let base = format!("Movies/Movie N{number} (2001)/Movie N{number} (2001)");
        fixture.write(&format!("{base}.mkv"), &"x".repeat(number as usize + 1));
        fixture.write(&format!("{base}.nfo"), &nfo(number));
        for name in ["-poster.jpg", "-fanart.jpg", ".de.srt"] {
            fixture.write(&format!("{base}{name}"), "x");
        }
    }
    let library = fixture.add_library("Movies", LibraryKind::Movies);
    while fixture.events.try_recv().is_ok() {}

    let start = Instant::now();
    let scan = fixture.app.start_scan(library);
    let mut first_items = None;
    while !fixture.app.jobs().iter().any(|job| job.progress.id == scan && job.progress.state == JobState::Done) {
        while let Ok(event) = fixture.events.try_recv() {
            if event == AppEvent::ItemsChanged(library) {
                first_items.get_or_insert_with(|| start.elapsed());
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    println!("first scan with NFO import: {:?}, first movies after {first_items:?}", start.elapsed());
    let rows = fixture.movies(library);
    assert!(rows.len() == 5000 && rows.iter().all(|row| row.genres == ["Drama"]));

    let probe = fixture.app.jobs().iter().find(|job| job.progress.kind == JobKind::Probe).unwrap().progress.id;
    fixture.end_of(probe);
    let start = Instant::now();
    assert_eq!(fixture.end_of(fixture.app.start_scan(library)), JobState::Done);
    let elapsed = start.elapsed();
    println!("unchanged rescan: {elapsed:?}");
    assert!(elapsed < Duration::from_secs(3));
    let start = Instant::now();
    wait(fixture.app.movies(None)).unwrap();
    println!("list: {:?}", start.elapsed());
    let start = Instant::now();
    let all: Vec<_> = rows.iter().map(|row| ItemRef::Movie(row.id)).collect();
    assert_eq!(wait(fixture.app.listed_titles(library, all.clone())).unwrap().len(), 5000);
    println!("titles for an export: {:?}", start.elapsed());
    let start = Instant::now();
    wait(fixture.app.studios(all)).unwrap();
    println!("studios: {:?}", start.elapsed());

    let items: Vec<_> = rows.iter().map(|row| ItemRef::Movie(row.id)).collect();
    let mut settings = wait(fixture.app.settings()).unwrap();
    "${parent}/${year} ${title}".clone_into(&mut settings.default_profile.templates.movie_folder);
    "${year} ${title}".clone_into(&mut settings.default_profile.templates.movie_file);
    wait(fixture.app.save_settings(settings)).unwrap();
    let start = Instant::now();
    let plan = wait(fixture.app.preview_rename(library, items.clone())).unwrap();
    let elapsed = start.elapsed();
    println!("rename preview: {elapsed:?} for {} items", plan.items.len());
    assert!(plan.items.len() == 5000 && elapsed < Duration::from_secs(2));

    let (start, preview) = (Instant::now(), WritePreview::default());
    let work = ItemWork::Change(vec![BulkChange::Watched(true)]);
    let previewed = fixture.app.preview_work(library, items.clone(), work, preview.clone());
    let (mut waited, mut saves) = (Duration::ZERO, 0);
    let mut movie = wait(fixture.app.movie(rows[0].id)).unwrap().unwrap();
    while preview.done() < items.len() {
        let mut after = movie.clone();
        after.user.rating = Some(if saves % 2 == 0 { 1. } else { 2. });
        let start = Instant::now();
        movie = wait(fixture.app.save_movie(movie, after, Files::AppOnly)).unwrap().item;
        (waited, saves) = (waited.max(start.elapsed()), saves + 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    wait(previewed).unwrap();
    println!("preview of a change: {:?} for {} files", start.elapsed(), preview.changes().len());
    println!("  longest of {saves} saves meanwhile: {waited:?}");
    let start = Instant::now();
    wait(fixture.app.save_movie(movie.clone(), movie, Files::Preview(WritePreview::default()))).unwrap();
    println!("  preview of one movie: {:?}", start.elapsed());

    for (label, change) in
        [("change with NFO files", BulkChange::Watched(true)), ("without a difference", BulkChange::Watched(true))]
    {
        let start = Instant::now();
        assert_eq!(fixture.finish(fixture.app.start_change(library, items.clone(), vec![change], Files::Write)), []);
        println!("{label}: {:?}", start.elapsed());
    }
    // The NFO files are newer than the first preview.
    let plan = wait(fixture.app.preview_rename(library, items)).unwrap();
    let start = Instant::now();
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    println!("rename: {:?}", start.elapsed());
}

/// Measures a library of `examples/generate_library.rs` with the real `ffprobe`, and leaves the data for the app:
///
/// `MEDIAMANAGER_LIBRARY=<generated folder> MEDIAMANAGER_DATA=<new folder> cargo test --release -p mm-app
/// --test performance generated -- --ignored --nocapture`
#[test]
#[ignore = "needs a generated library"]
fn a_generated_library() {
    let folder = |name| PathBuf::from(std::env::var_os(name).expect(name));
    let (media, data) = (folder("MEDIAMANAGER_LIBRARY"), folder("MEDIAMANAGER_DATA"));
    assert!(!data.join("library.db").exists(), "a new folder for the data, please");
    let world = World::default();
    let (app, events) =
        App::open_with(&data, &data.join("config"), Box::new(Secrets::default()), Box::new(world.clone())).unwrap();
    let fixture = Fixture { app, events, secrets: Secrets::default(), world, folder: tempfile::tempdir().unwrap() };
    let run = |label: &str, job| {
        let start = Instant::now();
        while matches!(
            fixture.app.jobs().iter().find(|status| status.progress.id == job).unwrap().progress.state,
            JobState::Queued | JobState::Running
        ) {
            std::thread::sleep(Duration::from_millis(1));
        }
        println!("{label}: {:?}, {} errors", start.elapsed(), fixture.app.job_errors(job).len());
    };
    let folders = [("Filme", LibraryKind::Movies), ("Serien", LibraryKind::Tv), ("Kinderserien", LibraryKind::Tv)];
    let libraries = folders
        .map(|(name, kind)| (name, wait(fixture.app.save_library(library(name, kind, &[&media.join(name)]))).unwrap()));
    for (name, library) in libraries {
        run(&format!("first scan of {name}"), fixture.app.start_scan(library));
        let probe = fixture.app.jobs().iter().rfind(|job| job.progress.kind == JobKind::Probe).unwrap().progress.id;
        run("  ffprobe", probe);
        run("  unchanged rescan", fixture.app.start_scan(library));
    }
    let start = Instant::now();
    let movies = wait(fixture.app.movies(Some(libraries[0].1))).unwrap();
    println!("list of {} movies: {:?}", movies.len(), start.elapsed());
    let start = Instant::now();
    let shows = wait(fixture.app.shows(None)).unwrap();
    println!(
        "list of {} shows, {} episodes: {:?}",
        shows.len(),
        shows.iter().map(|show| show.episode_count).sum::<u32>(),
        start.elapsed()
    );
    let start = Instant::now();
    for movie in &movies[..100] {
        wait(fixture.app.movie(movie.id)).unwrap().unwrap();
    }
    println!("a movie with all details: {:?}", start.elapsed() / 100);
    let start = Instant::now();
    wait(fixture.app.episodes(shows[0].id)).unwrap();
    println!("the {} episodes of a show: {:?}", shows[0].episode_count, start.elapsed());
}

#[test]
#[cfg_attr(debug_assertions, ignore = "measures the release build")]
fn twenty_thousand_tracks() {
    let fixture = fixture();
    for number in 0..20_000_usize {
        let (artist, album, track) = (number / 100, number / 10, number % 10 + 1);
        let (artist, title) = (format!("Artist N{artist}"), format!("Album N{album}"));
        let number = track.to_string();
        let tags = [("ARTIST", &*artist), ("ALBUM", &*title), ("TRACKNUMBER", &*number), ("GENRE", "Rock")];
        let folder = format!("Music/Rock/{artist}/[2001] {title}");
        let (extension, content) =
            if album % 2 == 0 { ("mp3", audio::mp3(&tags, 38 + track)) } else { ("flac", audio::flac(&tags, 60)) };
        fixture.write_bytes(&format!("{folder}/{track}.{extension}"), &content);
        if track == 1 {
            fixture.write(&format!("{folder}/folder.jpg"), "x");
            fixture.write(&format!("{folder}/album.nfo"), &format!("<album><title>{title}</title></album>"));
        }
    }
    let library = fixture.add_library("Music", LibraryKind::Music);
    let scan = || {
        let start = Instant::now();
        assert_eq!(fixture.end_of(fixture.app.start_scan(library)), JobState::Done);
        start.elapsed()
    };
    let first = scan();
    println!("first scan of the music: {first:?}");
    assert!(first < Duration::from_secs(30));
    let again = scan();
    println!("unchanged rescan: {again:?}");
    assert!(again < Duration::from_secs(3));

    let start = Instant::now();
    let albums = wait(fixture.app.albums(None)).unwrap();
    let artists = wait(fixture.app.artists(None)).unwrap();
    let elapsed = start.elapsed();
    println!("albums and artists: {elapsed:?}");
    assert!(albums.len() == 2000 && albums.iter().all(|album| album.track_count == 10));
    assert!(artists.len() == 200 && artists.iter().all(|artist| artist.has_folder));
    assert!(elapsed < Duration::from_secs(1));
}
