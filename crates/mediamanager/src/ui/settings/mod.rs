//! The settings, a window of their own.

mod view;

use gpui_kit::component::TitleBar;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Global, TitlebarOptions, WindowBounds, WindowOptions, point, px,
    size,
};

use crate::app::i18n::t;
use view::SettingsView;

struct SettingsWindow(AnyWindowHandle);

impl Global for SettingsWindow {}

/// Brings the settings window to the front, or opens it.
pub fn open(cx: &mut App) {
    if let Some(open) = cx.try_global::<SettingsWindow>().map(|window| window.0) {
        // Deferred: this may run while the settings window itself handles the shortcut.
        cx.defer(move |cx| {
            if open.update(cx, |_, window, _| window.activate_window()).is_err() {
                cx.remove_global::<SettingsWindow>();
                open_window(cx);
            }
        });
        return;
    }
    open_window(cx);
}

fn open_window(cx: &mut App) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1080.), px(760.)), cx))),
        window_min_size: Some(size(px(860.), px(600.))),
        titlebar: Some(TitlebarOptions {
            title: Some(t("shell.settings").into()),
            traffic_light_position: Some(point(px(14.), px(18.))),
            ..TitleBar::title_bar_options()
        }),
        ..TitleBar::window_options()
    };
    let opened = gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| SettingsView::new(window, cx)));
    cx.spawn(async move |cx| {
        if let Ok((handle, _)) = opened.await {
            cx.update(|cx| cx.set_global(SettingsWindow(handle)));
        }
    })
    .detach();
}
