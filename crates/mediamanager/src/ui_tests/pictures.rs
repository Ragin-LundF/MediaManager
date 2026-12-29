//! Pictures of the app in demo mode, painted by the real renderer without a screen. Run by hand:
//!
//! `MEDIAMANAGER_PICTURES='wall=lib/movies table=lib/movies?layout=table&keys=x' cargo test -p mediamanager pictures --
//! --ignored`
//!
//! Every word is `name=link`, see [`Link`]. They land in `target/screenshots`.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::platform::current_headless_renderer;
use gpui_kit::{HeadlessAppContext, InputEvent as _, KeyUpEvent, px, size};
use gpui_platform_apple::AppleTextSystem;

use mm_domain::ids::ItemRef;

use crate::app::actions::{ExportList, OpenPalette, SaveView};
use crate::app::demo::link::Link;
use crate::app::demo::movie::{duplicates, movie};
use crate::app::demo::{MOVIES, SERIES};
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::title::Title;
use crate::assets::Assets;
use crate::ui::shell::window::open_main_window;
use crate::ui::widgets::media::versions;

#[test]
#[ignore = "paints pictures; run by hand"]
fn pictures() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&folder).unwrap();
    let scenes = std::env::var("MEDIAMANAGER_PICTURES").unwrap_or_else(|_| "wall=lib/movies".to_owned());
    for scene in scenes.split_whitespace() {
        let (name, link) = scene.split_once('=').expect("name=link");
        paint(&folder.join(format!("{name}.png")), &Link::parse(link));
    }
}

fn paint(file: &Path, link: &Link) {
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(AppleTextSystem::new()),
        Arc::new(Assets),
        current_headless_renderer,
    );
    let opened = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::prepare_demo(link, cx);
        let (width, height) = link.window.unwrap_or((1440., 920.));
        open_main_window(link.route.clone(), size(px(width), px(height)), cx)
    });
    cx.run_until_parked();
    let (window, workspace) = cx.foreground_executor.block_test(opened).unwrap();
    cx.update_window(window, |_, window, cx| {
        window.activate_window();
        workspace.update(cx, |workspace, cx| match link.overlay.as_deref() {
            Some("palette") => window.dispatch_action(Box::new(OpenPalette), cx),
            Some("activity") => workspace.set_activity_open(true, window, cx),
            Some("export") => window.dispatch_action(Box::new(ExportList), cx),
            Some("save") => window.dispatch_action(Box::new(SaveView), cx),
            Some("confirm") => crate::ui::confirm::open_demo(window, cx),
            Some("versions") => {
                let mut ids = LibraryData::global(cx).shelf(MOVIES).unwrap().titles.iter().map(Title::item);
                let movie = ids.find_map(|item| {
                    let ItemRef::Movie(id) = item else { return None };
                    movie(id, cx).filter(|movie| versions(&movie.files).len() > 1)
                });
                crate::ui::versions::edit(MOVIES, &movie.unwrap(), window, cx);
            }
            Some("order") => {
                let Route::Show(show) = *workspace.route() else { panic!("no show") };
                crate::ui::tv::open_order(SERIES, show, window, cx);
            }
            Some("numbers") => {
                let Route::Show(show) = *workspace.route() else { panic!("no show") };
                let episodes = crate::app::demo::tv::episodes(show, cx);
                let items: Vec<_> = episodes.iter().take(5).map(|row| ItemRef::Episode(row.id)).collect();
                crate::ui::tv::open_numbers(SERIES, &items, window, cx);
            }
            Some("merge") => crate::ui::versions::merge(MOVIES, duplicates(cx).movies.swap_remove(2), window, cx),
            _ => {}
        });
    })
    .unwrap();
    settle(&mut cx);
    for key in link.keys.clone() {
        cx.update_window(window, |_, window, cx| {
            window.dispatch_keystroke(key.clone(), cx);
            // Buttons click when the key is let go.
            window.dispatch_event(KeyUpEvent { keystroke: key }.to_platform_input(), cx);
        })
        .unwrap();
        settle(&mut cx);
    }
    cx.capture_screenshot(window).unwrap().save(file).unwrap();
}

/// Lets pictures load and movements end.
fn settle(cx: &mut HeadlessAppContext) {
    for _ in 0..8 {
        cx.run_until_parked();
        cx.advance_clock(Duration::from_millis(100));
        for window in cx.update(|cx| cx.windows()) {
            let _ = cx.update_window(window, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
        }
    }
}
