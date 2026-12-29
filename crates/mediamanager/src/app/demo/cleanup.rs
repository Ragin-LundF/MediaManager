use std::path::PathBuf;

use gpui_kit::{App, AppContext as _, Task};
use mm_app::{Error, Leftover, LeftoverKind, Leftovers, Result};
use mm_domain::ids::LibraryId;

use super::scrape::State;
use super::{DOCUMENTARIES, KIDS, MOVIES, SERIES};
use crate::app::library_data::LibraryData;

const FOUND: [(LeftoverKind, LibraryId, &str, u64); 13] = [
    (LeftoverKind::EmptyFolder, MOVIES, "Paper Lanterns (2011)", 0),
    (LeftoverKind::EmptyFolder, MOVIES, "The Long Ferry (1974)", 0),
    (LeftoverKind::EmptyFolder, SERIES, "Harbour Nine/Season 04", 0),
    (LeftoverKind::NoVideo, MOVIES, "A Winter in Blue (2003)", 4_812_300),
    (LeftoverKind::NoVideo, MOVIES, "Copper Sky (1988)", 12_904_110),
    (LeftoverKind::NoVideo, KIDS, "Pip and the Kite", 2_120_000),
    (
        LeftoverKind::NoVideo,
        DOCUMENTARIES,
        "Rivers of the North/The Very Long Way from the Glacier down to the Sea and Back Again (2016)",
        38_400_000,
    ),
    (LeftoverKind::Sample, MOVIES, "Night Train East (2019)/Sample", 41_200_000),
    (LeftoverKind::Sample, MOVIES, "Salt Road (1998)/salt.road.1998.1080p-sample.mkv", 28_650_000),
    (LeftoverKind::Unwanted, MOVIES, "Night Train East (2019)/RELEASE.txt", 1_240),
    (LeftoverKind::Unwanted, MOVIES, "Salt Road (1998)/www.example.test.url", 118),
    (LeftoverKind::Unwanted, SERIES, "Harbour Nine/Season 01/harbour.nine.s01.sfv", 2_310),
    (LeftoverKind::Unwanted, KIDS, "Moss Hollow/Season 02/readme.txt", 640),
];
/// What is in the folders without a video, with its part of their size in percent.
const INSIDE: [(&str, u64); 5] = [
    ("fanart.jpg", 55),
    ("Movie.nfo", 1),
    ("poster.jpg", 20),
    ("extrafanart/fanart1.jpg", 22),
    ("Subs/english.srt", 2),
];
const MANY: usize = 10_000;

/// The states `none`, `error`, `away`, `incomplete`, `looking` and `many`.
pub fn leftovers(libraries: &[LibraryId], cx: &App) -> Task<Result<Option<Leftovers>>> {
    if State::is("looking", cx) {
        return cx.background_spawn(std::future::pending());
    }
    if State::is("error", cx) {
        return Task::ready(Err(Error::Internal));
    }
    let data = LibraryData::global(cx);
    let sample = |kind, library: LibraryId, path: String, size| {
        let root = data.library(library)?.roots.first()?.id;
        let files = INSIDE.map(|(name, percent)| (name, size / 100 * percent));
        let files = if kind == LeftoverKind::NoVideo { &files[..] } else { &[] };
        let size = if files.is_empty() { size } else { files.iter().map(|(_, size)| size).sum() };
        libraries.contains(&library).then(|| Leftover::sample(library, root, kind, PathBuf::from(path), size, files))
    };
    let mut found: Vec<Leftover> = Vec::new();
    if State::is("many", cx) {
        let kind = LeftoverKind::NoVideo;
        found.extend((0..MANY).filter_map(|index| sample(kind, MOVIES, format!("Gone {index:05}"), 1_000_000)));
    } else if !State::is("none", cx) {
        found.extend(
            FOUND.into_iter().filter_map(|(kind, library, path, size)| sample(kind, library, path.to_owned(), size)),
        );
    }
    let folder = |state| State::is(state, cx).then(|| PathBuf::from("/Volumes/Family/Kids")).into_iter().collect();
    Task::ready(Ok(Some(Leftovers { found, away: folder("away"), incomplete: folder("incomplete") })))
}
