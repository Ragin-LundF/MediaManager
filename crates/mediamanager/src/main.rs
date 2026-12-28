//! `MediaManager`: a native desktop app for movie and TV collections, built with GPUI and gpui-component.

mod app;
mod assets;
mod svg;
mod ui;
#[cfg(test)]
mod ui_tests;

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, AsyncApp, px, size};
use mm_domain::settings::{Settings, UiLanguage};

use app::actions::OpenPalette;
use app::demo::link::Link;
use app::library_data::LibraryData;
use app::library_look::LibraryLook;
use app::route::Route;
use ui::shell::window::{DEFAULT_SIZE, open_main_window};

fn main() {
    let filter = tracing_subscriber::EnvFilter::try_from_env("MEDIAMANAGER_LOG").unwrap_or_else(|_| "warn".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).init();

    gpui_kit::application().with_assets(assets::Assets).run(|cx| {
        gpui_kit::init(cx);
        let demo = Link::from_env();
        let settings = demo.as_ref().map_or_else(Settings::default, |link| Settings {
            appearance: link.appearance.clone(),
            ..Settings::default()
        });
        start(settings, demo.as_ref(), cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let route = demo.as_ref().map_or_else(|| first_route(cx), |link| link.route.clone());
        let window_size = demo
            .as_ref()
            .and_then(|link| link.window)
            .map_or(DEFAULT_SIZE, |(width, height)| size(px(width), px(height)));
        let opened = open_main_window(route, window_size, cx);
        let draws_unasked = demo.as_ref().is_some_and(|link| link.draws_unasked);
        let (overlay, keys) = demo.map_or_else(Default::default, |link| (link.overlay, link.keys));
        cx.spawn(async move |cx| {
            let (handle, workspace) = opened.await.expect("open the main window");
            cx.update(|cx| {
                cx.activate(true);
                let _ = handle.update(cx, |_, window, cx| {
                    workspace.update(cx, |workspace, cx| match overlay.as_deref() {
                        Some("palette") => window.dispatch_action(Box::new(OpenPalette), cx),
                        Some("activity") => workspace.set_activity_open(true, window, cx),
                        Some("settings") => cx.defer(ui::settings::open),
                        _ => {}
                    });
                    window.defer(cx, move |window, cx| {
                        for key in keys {
                            window.dispatch_keystroke(key, cx);
                        }
                    });
                });
            });
            if draws_unasked {
                draw_unasked(cx).await;
            }
        })
        .detach();
    });
}

/// macOS draws a window anew when its size changes, even while the screen is locked. For screenshots only.
async fn draw_unasked(cx: &mut AsyncApp) {
    for step in [1., -1., 1., -1.] {
        cx.background_executor().timer(Duration::from_millis(600)).await;
        cx.update(|cx| {
            for window in cx.windows() {
                let _ = window.update(cx, |_, window, _| {
                    let now = window.viewport_size();
                    window.resize(size(now.width, now.height + px(step)));
                });
            }
        });
    }
}

/// Everything the windows need: settings, texts, look, fonts, images, data, actions. In this order.
fn start(settings: Settings, demo: Option<&Link>, cx: &mut App) {
    let fonts = assets::FONTS.iter().map(|font| Cow::Borrowed(*font)).collect();
    cx.text_system().add_fonts(fonts).expect("the bundled fonts load");
    let german = settings.appearance.language == UiLanguage::German;
    app::settings_model::init(settings, cx);
    ui::theme::apply(cx);
    ui::images::init(cx);
    let look = LibraryLook::default();
    if let Some(link) = demo {
        cx.set_global(LibraryLook { layout: link.layout, cover_width: link.cover_width.unwrap_or(look.cover_width) });
        app::demo::install(german, cx);
    } else {
        cx.set_global(look);
        // B20: mm-app fills the data and loads the images.
        cx.set_global(LibraryData::new(Arc::new(|_, _| None)));
    }
    app::actions::init(cx);
}

fn first_route(cx: &App) -> Route {
    LibraryData::global(cx).libraries().first().map_or(Route::FirstRun, |library| Route::library(library.id))
}
