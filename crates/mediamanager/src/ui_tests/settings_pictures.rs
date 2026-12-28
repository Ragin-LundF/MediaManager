//! Pictures of the settings window in demo mode, without a screen; see `pictures.rs`. Run by hand:
//!
//! `MEDIAMANAGER_PICTURES='servers=servers?theme=vorspann&mode=dark&lang=de' cargo test -p mediamanager settings_pictures
//! -- --ignored`
//!
//! The path is a group in lower case, `library` for the settings of one library, or `find-<words>` for the search.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::platform::current_headless_renderer;
use gpui_kit::{AppContext as _, Bounds, HeadlessAppContext, WindowBounds, WindowOptions, px, size};
use gpui_platform_apple::AppleTextSystem;

use crate::app::demo::link::Link;
use crate::assets::Assets;
use crate::ui::settings::{Group, SettingsView};

#[test]
#[ignore = "paints pictures; run by hand"]
fn settings_pictures() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&folder).unwrap();
    let scenes = std::env::var("MEDIAMANAGER_PICTURES").unwrap_or_else(|_| "settings-servers=servers".to_owned());
    for scene in scenes.split_whitespace() {
        let (name, link) = scene.split_once('=').expect("name=link");
        paint(&folder.join(format!("{name}.png")), link);
    }
}

fn paint(file: &Path, link: &str) {
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(AppleTextSystem::new()),
        Arc::new(Assets),
        current_headless_renderer,
    );
    let page = link.split('?').next().unwrap_or_default();
    let look = Link::parse(link);
    let (width, height) = look.window.unwrap_or((1080., 760.));
    let opened = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::prepare_demo(&look, cx);
        let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..WindowOptions::default() };
        gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| SettingsView::new(window, cx)))
    });
    cx.run_until_parked();
    let (window, view) = cx.foreground_executor.block_test(opened).unwrap();
    cx.update_window(window, |_, window, cx| {
        window.activate_window();
        view.update(cx, |view, cx| {
            if let Some(words) = page.strip_prefix("find-") {
                view.find(&words.replace('+', " "), window, cx);
            } else if page == "library" {
                view.open_library(crate::app::demo::MOVIES, window, cx);
            } else {
                let group = Group::ALL.into_iter().find(|group| format!("{group:?}").to_lowercase() == page);
                view.open_group(group.unwrap_or(Group::Libraries), window, cx);
            }
        });
    })
    .unwrap();
    for _ in 0..8 {
        cx.run_until_parked();
        cx.advance_clock(Duration::from_millis(100));
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
        .unwrap();
    }
    cx.capture_screenshot(window).unwrap().save(file).unwrap();
}
