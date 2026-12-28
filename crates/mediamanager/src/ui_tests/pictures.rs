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

use crate::app::actions::OpenPalette;
use crate::app::demo::link::Link;
use crate::assets::Assets;
use crate::ui::shell::window::open_main_window;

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
