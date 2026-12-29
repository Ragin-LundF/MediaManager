//! Videos that may be damaged: how they show, and the check.

use std::fs;

use gpui_kit::TestAppContext;
use mm_domain::ids::ItemRef;
use mm_domain::jobs::{ErrorCode, JobKind};

use super::harness::{start, wait};
use super::movie::{click, go, movie_named, real_library, titles, wait_for};
use crate::app::backend::{Backend, has_ended};
use crate::app::commands::check_videos;
use crate::app::demo::link::Link;
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::title::Gap;

/// The head of an MKV file whose content should have 8,339,008 bytes, and nothing after it.
const CUT: [u8; 17] =
    [0x1a, 0x45, 0xdf, 0xa3, 0x80, 0x18, 0x53, 0x80, 0x67, 0x01, 0x00, 0x00, 0x00, 0x00, 0x7f, 0x42, 0x40];

#[gpui_kit::test]
fn the_check_finds_a_cut_video_and_its_page_says_so(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = real_library(temp.path(), &["Salt Road (1998)", "Tin Moon (2003)"], cx);
    let film = temp.path().join("Films/Tin Moon (2003)/Tin Moon (2003).mkv");
    let mut content = CUT.to_vec();
    content.resize(5000, 0);
    fs::write(film, content).unwrap();
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let scan = app.start_scan(library);
    wait(cx, "the scan ends", move |_, cx| {
        LibraryData::global(cx).jobs().iter().any(|job| job.progress.id == scan && has_ended(job))
    });

    cx.update(|window, cx| check_videos(library, window, cx));
    wait(cx, "the check ends", |_, cx| {
        LibraryData::global(cx).jobs().iter().any(|job| job.progress.kind == JobKind::Check && has_ended(job))
    });
    let movie = movie_named(library, "Tin Moon", cx);
    let check = app.jobs().into_iter().find(|job| job.progress.kind == JobKind::Check).unwrap().progress.id;
    let errors = app.job_errors(check);
    let cut = errors.iter().find(|error| error.item == Some(ItemRef::Movie(movie))).unwrap();
    assert_eq!(cut.code, ErrorCode::EndsEarly);
    wait(cx, "the list shows it", move |_, cx| {
        titles(library, cx).iter().any(|title| title.item() == ItemRef::Movie(movie) && title.has(Gap::Damaged))
    });

    go(&workspace, Route::Movie(movie), cx);
    wait_for("damaged-file", cx);
}

#[gpui_kit::test]
fn a_show_leads_to_its_damaged_episode(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/series", cx);
    go(&workspace, Link::parse("show/series-4").route, cx);
    assert!(cx.debug_bounds("damaged-video").is_none());
    click("PushButton primary", cx);
    assert!(cx.debug_bounds("damaged-video").is_some(), "the panel says why");
    assert!(cx.debug_bounds("PushButton open-folder").is_some());
}
