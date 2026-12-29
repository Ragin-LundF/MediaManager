//! Time and memory while a large library scrolls by, painted by the real renderer without a screen. Run by hand on the
//! data that `mm-app/tests/performance.rs` leaves:
//!
//! `MEDIAMANAGER_DATA=<folder> cargo test --release -p mediamanager scrolling -- --ignored --nocapture`

use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::platform::current_headless_renderer;
use gpui_kit::{AnyWindowHandle, HeadlessAppContext, PlatformInput, ScrollDelta, ScrollEvent, point, px, size};
use gpui_platform_apple::AppleTextSystem;

use mm_domain::ids::LibraryId;

use crate::app::backend;
use crate::app::demo::MUSIC;
use crate::app::demo::link::Link;
use crate::app::library_data::LibraryData;
use crate::app::library_look::{Layout, Looks};
use crate::app::route::Route;
use crate::assets::Assets;
use crate::ui::images;
use crate::ui::shell::window::open_main_window;

const FRAMES: usize = 600;

#[test]
#[ignore = "needs a large library"]
fn scrolling_through_every_layout() {
    assert!(std::env::var_os("MEDIAMANAGER_DATA").is_some(), "not the library of the user");
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(AppleTextSystem::new()),
        Arc::new(Assets),
        current_headless_renderer,
    );
    cx.allow_parking();
    println!("empty: {}", footprint());
    let start = Instant::now();
    let opened = cx.foreground_executor.block_test(backend::open(backend::data_folder().unwrap())).unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::prepare(opened.settings.clone(), opened.looks.clone(), cx);
        backend::connect(opened, cx);
        crate::app::actions::init(cx);
    });
    let library = cx.update(|cx| LibraryData::global(cx).libraries()[0].id);
    let window = cx.update(|cx| open_main_window(Route::library(library), size(px(1440.), px(920.)), cx));
    let window = cx.foreground_executor.block_test(window).unwrap().0;
    while cx.update(|cx| LibraryData::global(cx).shelf(library).is_none()) {
        cx.advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
        std::thread::sleep(Duration::from_micros(200));
    }
    frame(&mut cx, window);
    println!("start to the first frame with titles: {:?}, {}", start.elapsed(), footprint());

    measure(
        &mut cx,
        window,
        library,
        &[Layout::Posters, Layout::Shelf, Layout::Table, Layout::Folders, Layout::Posters],
    );
}

/// 2,500 invented albums; needs no data.
#[test]
#[ignore = "measures the release build"]
fn scrolling_through_music() {
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(AppleTextSystem::new()),
        Arc::new(Assets),
        current_headless_renderer,
    );
    let link = Link::parse("lib/music");
    let window = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::prepare_demo(&link, cx);
        open_main_window(link.route.clone(), size(px(1440.), px(920.)), cx)
    });
    cx.run_until_parked();
    let window = cx.foreground_executor.block_test(window).unwrap().0;
    frame(&mut cx, window);
    measure(&mut cx, window, MUSIC, &[Layout::Posters, Layout::Table, Layout::Folders]);
}

fn measure(cx: &mut HeadlessAppContext, window: AnyWindowHandle, library: LibraryId, layouts: &[Layout]) {
    for layout in layouts {
        cx.update(|cx| Looks::change(library, cx, |look| look.layout = *layout));
        scroll(cx, window, 1_000_000.);
        let mut times: Vec<Duration> = (0..FRAMES)
            .map(|_| {
                scroll(cx, window, -300.);
                frame(cx, window)
            })
            .collect();
        times.sort_unstable();
        let pictures = cx.update(|cx| images::ready(cx));
        println!(
            "{layout:?}: a frame takes {:?}, the slowest of {FRAMES} {:?}; {pictures} pictures, {}",
            times[FRAMES / 2],
            times[FRAMES - 1],
            footprint()
        );
    }
}

/// -300 points per frame are a fast swipe: 600 frames pass all covers of 5,000 movies.
fn scroll(cx: &mut HeadlessAppContext, window: AnyWindowHandle, by: f32) {
    let event = ScrollEvent {
        position: point(px(700.), px(500.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(by))),
        ..ScrollEvent::default()
    };
    cx.update_window(window, |_, window, cx| window.dispatch_event(PlatformInput::Scroll(event), cx)).unwrap();
}

/// Draws and shows a frame, and tells how long the main thread needed to draw it.
fn frame(cx: &mut HeadlessAppContext, window: AnyWindowHandle) -> Duration {
    cx.run_until_parked();
    cx.advance_clock(Duration::from_millis(16));
    let start = Instant::now();
    cx.update_window(window, |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    })
    .unwrap();
    let time = start.elapsed();
    cx.capture_screenshot(window).unwrap();
    time
}

/// Physical memory, as the Activity Monitor shows it.
fn footprint() -> String {
    let output = Command::new("footprint").args(["-p", &std::process::id().to_string()]).output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let line = text.lines().find_map(|line| line.split_once("Footprint: ")).map_or("no footprint", |(_, size)| size);
    line.split(" (").next().unwrap_or(line).to_owned()
}
