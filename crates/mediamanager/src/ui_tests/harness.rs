//! Shared helpers: starts the app as `main` does, in a test window.

use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use mm_domain::settings::{AppearanceSettings, Settings, UiLanguage};

use crate::app;
use crate::ui::shell::{Workspace, window};

/// Opens the main window with English texts, whatever the language of this computer.
pub fn start(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let appearance = AppearanceSettings { language: UiLanguage::English, ..Default::default() };
    let opened = cx.update(|cx| {
        gpui_kit::init(cx);
        app::settings_model::init(Settings { appearance, ..Default::default() }, cx);
        app::actions::init(cx);
        window::open_main_window(cx)
    });
    cx.disable_accessibility();
    let (handle, workspace) = cx.foreground_executor.block_test(opened).expect("open the main window");
    let cx = VisualTestContext::from_window(handle, cx).into_mut();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (workspace, cx)
}
