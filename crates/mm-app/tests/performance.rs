//! Run: `cargo test --release -p mm-app --test performance -- --nocapture`
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::time::{Duration, Instant};

use common::{fixture, wait};
use mm_app::{AppEvent, BulkChange};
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

    for (label, change) in
        [("change with NFO files", BulkChange::Watched(true)), ("without a difference", BulkChange::Watched(true))]
    {
        let start = Instant::now();
        assert_eq!(fixture.finish(fixture.app.start_change(library, items.clone(), change)), []);
        println!("{label}: {:?}", start.elapsed());
    }
    // The NFO files are newer than the first preview.
    let plan = wait(fixture.app.preview_rename(library, items)).unwrap();
    let start = Instant::now();
    assert_eq!(fixture.finish(fixture.app.start_rename(library, plan)), []);
    println!("rename: {:?}", start.elapsed());
}
