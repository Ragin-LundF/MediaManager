//! Scans that start by themselves, with the real reports of the system.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use std::collections::HashMap;
use std::fs;
use std::time::Duration;

use common::world::{in_set, movie};
use common::{Fixture, movies_in, scrape, wait};
use mm_app::{Files, Patience};
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::JobKind;
use mm_domain::library::LibraryKind;

const PATIENCE: Patience = Patience { quiet: Duration::from_millis(300), longest: Duration::from_secs(5) };

fn own_scans(fixture: &Fixture, library: LibraryId) -> usize {
    let jobs = fixture.app.jobs();
    jobs.iter().filter(|job| job.is_quiet && job.progress.kind == JobKind::Scan && job.library == Some(library)).count()
}

fn wait_for_titles(fixture: &Fixture, library: LibraryId, titles: &[&str]) {
    for _ in 0..3000 {
        if fixture.titles(library) == titles {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("still {:?}", fixture.titles(library));
}

#[test]
fn files_of_others_are_found_and_those_of_the_app_are_not_scanned() {
    let (fixture, movies) = movies_in(&[("Heat.1995/Heat.1995.mkv", "video"), ("Up (2009)/Up (2009).mkv", "video")]);
    fixture.world.add_movie(in_set(movie("949", "Heat", 1995), "7", "Heat Collection"));
    let others = fixture.add_library("Others", LibraryKind::Movies);
    fixture.app.scan_by_itself(HashMap::new(), PATIENCE);
    // Until the folders are watched, a change can go unseen.
    std::thread::sleep(Duration::from_secs(1));

    assert_eq!(scrape(&fixture, movies, "Heat"), []);
    let items: Vec<ItemRef> = fixture.movies(movies).iter().map(|movie| ItemRef::Movie(movie.id)).collect();
    let plan = wait(fixture.app.preview_rename(movies, items)).unwrap();
    assert_ne!(plan.items, []);
    assert_eq!(fixture.finish(fixture.app.start_rename(movies, plan)), []);
    let up = ItemRef::Movie(fixture.movie(movies, "Up").id);
    assert_eq!(fixture.finish(fixture.app.start_trash(movies, vec![up], Files::Write)), []);
    assert_ne!(fixture.files("Movies"), ["Heat.1995/Heat.1995.mkv"]);

    // Reported after all that.
    fixture.write("Others/Alien (1979)/Alien.mkv", "video");
    wait_for_titles(&fixture, others, &["Alien"]);
    assert_eq!((own_scans(&fixture, movies), own_scans(&fixture, others)), (0, 1));

    // A folder that is moved in as a whole is one report.
    fixture.write("Downloads/Dune (2021)/Dune.mkv", "video");
    fs::rename(fixture.path("Downloads/Dune (2021)"), fixture.path("Movies/Dune (2021)")).unwrap();
    wait_for_titles(&fixture, movies, &["Dune", "Heat"]);
    assert!(fixture.app.finish(Duration::from_secs(5)));
}
