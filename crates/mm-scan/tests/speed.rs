//! Run by hand: `cargo test -p mm-scan --release --test speed -- --ignored --nocapture`

mod common;

use std::time::Instant;

use common::{Library, remember};
use mm_domain::library::LibraryKind;
use mm_scan::RootScan;

fn measure(name: &str, kind: LibraryKind, files: &[String], items: impl Fn(&RootScan) -> usize, expected: usize) {
    let files: Vec<_> = files.iter().map(String::as_str).collect();
    let library = Library::new(kind, &files);
    let start = Instant::now();
    let scan = library.scan(&[]);
    println!("{name}, first: {:?}", start.elapsed());
    assert_eq!(items(&scan), expected);
    let known = remember(&scan);
    let start = Instant::now();
    assert_eq!(library.scan(&known), RootScan::default());
    println!("{name}, unchanged: {:?}", start.elapsed());
}

#[test]
#[ignore = "a measurement"]
fn big_libraries() {
    let names = |index| {
        let base = format!("Some Movie N{index} (2001)");
        ["/{}.mkv", "/{}.nfo", "/{}-poster.jpg", "/{}-fanart.jpg", "/{}.de.srt"].map(|name| name.replace("{}", &base))
    };
    let folders: Vec<_> =
        (0..5000).flat_map(|index| names(index).map(|name| format!("Some Movie N{index} (2001){name}"))).collect();
    measure("5000 movie folders", LibraryKind::Movies, &folders, |scan| scan.movies.len(), 5000);
    let shared: Vec<_> = (0..5000).flat_map(|index| names(index).map(|name| format!("All{name}"))).collect();
    measure("5000 movies in one folder", LibraryKind::Movies, &shared, |scan| scan.movies.len(), 5000);
    let episodes: Vec<_> = (0..400)
        .flat_map(|show| (0..50).map(move |episode| (show, episode)))
        .flat_map(|(show, episode)| {
            let base = format!("Show {show}/Season {}/Show {show} S{:02}E{episode:02}", episode / 10, episode / 10);
            [format!("{base}.mkv"), format!("{base}.nfo"), format!("{base}-thumb.jpg")]
        })
        .collect();
    let count = |scan: &RootScan| scan.shows.iter().map(|show| show.episodes.len()).sum();
    measure("400 shows with 20000 episodes", LibraryKind::Tv, &episodes, count, 20_000);
}
