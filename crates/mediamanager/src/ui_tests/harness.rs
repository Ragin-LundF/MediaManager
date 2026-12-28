//! Shared helpers: starts the app as `main` does, in a test window.

use gpui_kit::{Entity, TestAppContext, VisualTestContext, px, size};

use crate::app::demo::link::Link;
use crate::ui::shell::{Workspace, window};

/// Opens the main window in demo mode with English texts. `link` as for `MEDIAMANAGER_DEMO`.
pub fn start<'a>(link: &str, cx: &'a mut TestAppContext) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let link = Link::parse(link);
    let opened = cx.update(|cx| {
        gpui_kit::init(cx);
        let settings = mm_domain::settings::Settings {
            appearance: link.appearance.clone(),
            ..mm_domain::settings::Settings::default()
        };
        crate::start(settings, Some(&link), cx);
        let (width, height) = link.window.unwrap_or((1440., 920.));
        window::open_main_window(link.route.clone(), size(px(width), px(height)), cx)
    });
    cx.disable_accessibility();
    let (handle, workspace) = cx.foreground_executor.block_test(opened).expect("open the main window");
    let cx = VisualTestContext::from_window(handle, cx).into_mut();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (workspace, cx)
}
