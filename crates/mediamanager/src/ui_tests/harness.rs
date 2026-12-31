//! Shared helpers: starts the app as `main` does, in a test window.

use std::path::Path;
use std::time::Duration;

use gpui_kit::{App, Entity, Pixels, Size, TestAppContext, VisualTestContext, Window, px, size};

use mm_domain::settings::UiLanguage;

use crate::app::backend::{self, Opened};
use crate::app::demo::link::Link;
use crate::app::route::Route;
use crate::app::settings_model::SettingsModel;
use crate::ui::shell::{Workspace, window};

/// Whether the app asks before it writes files. Only the tests of the question switch it on.
pub fn ask_before_writing(on: bool, cx: &mut VisualTestContext) {
    cx.update(|_, cx| cx.global_mut::<SettingsModel>().0.ask_before_writing = on);
}

/// Opens the main window in demo mode with English texts. `link` as for `MEDIAMANAGER_DEMO`.
pub fn start<'a>(link: &str, cx: &'a mut TestAppContext) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    cx.disable_accessibility();
    start_accessible(link, cx)
}

/// Like [`start`], for a test that turns a screen reader on.
pub fn start_accessible<'a>(link: &str, cx: &'a mut TestAppContext) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let link = Link::parse(link);
    let (width, height) = link.window.unwrap_or((1440., 920.));
    open(link.route.clone(), size(px(width), px(height)), |cx| crate::prepare_demo(&link, cx), cx)
}

/// Opens the main window on the real library in `folder`, a temporary one.
pub fn start_real<'a>(folder: &Path, cx: &'a mut TestAppContext) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let opened = cx.foreground_executor.block_test(backend::open(folder.to_owned())).expect("open the library");
    start_on(opened, cx)
}

/// Opens the main window on a library that is open already.
pub fn start_on(mut opened: Opened, cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.disable_accessibility();
    // Not the language of the system.
    opened.settings.appearance.language = UiLanguage::English;
    let (workspace, cx) = open(
        Route::FirstRun,
        size(px(1440.), px(920.)),
        |cx| {
            crate::prepare(opened.settings.clone(), opened.looks.clone(), cx);
            backend::connect(opened, cx);
            crate::app::actions::init(cx);
        },
        cx,
    );
    let route = cx.update(|_, cx| crate::first_route(cx));
    cx.update(|window, cx| workspace.update(cx, |workspace, cx| workspace.go(route, window, cx)));
    (workspace, cx)
}

/// Waits for work on real threads until `check` holds.
#[track_caller]
pub fn wait(cx: &mut VisualTestContext, what: &str, check: impl Fn(&mut Window, &mut App) -> bool) {
    for _ in 0..1000 {
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
        if cx.update(&check) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never happened: {what}");
}

fn open(
    route: Route,
    size: Size<Pixels>,
    prepare: impl FnOnce(&mut App),
    cx: &mut TestAppContext,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    let opened = cx.update(|cx| {
        gpui_kit::init(cx);
        prepare(cx);
        window::open_main_window(route, size, cx)
    });
    let (handle, workspace) = cx.foreground_executor.block_test(opened).expect("open the main window");
    let cx = VisualTestContext::from_window(handle, cx).into_mut();
    ask_before_writing(false, cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (workspace, cx)
}
