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

use gpui_kit::{App, AppContext as _, AsyncApp, PromptLevel, px, size};
use mm_domain::settings::{Settings, UiLanguage};

use app::actions::OpenPalette;
use app::backend::{self, Opened};
use app::demo::link::Link;
use app::i18n::t;
use app::library_data::LibraryData;
use app::library_look::{LibraryLook, Looks, Order};
use app::route::Route;
use ui::shell::window::{DEFAULT_SIZE, open_main_window};

fn main() {
    let filter = tracing_subscriber::EnvFilter::try_from_env("MEDIAMANAGER_LOG").unwrap_or_else(|_| "warn".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).init();

    gpui_kit::application().with_assets(assets::Assets).run(|cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                backend::quit(cx);
            }
        })
        .detach();
        if let Some(link) = Link::from_env() {
            show_demo(link, cx);
            return;
        }
        let opened = cx.background_spawn(backend::open(backend::data_folder()));
        cx.spawn(async move |cx| {
            let opened = opened.await;
            cx.update(|cx| match opened {
                Ok(opened) => show(opened, cx),
                Err(error) => show_failure(&error, cx),
            });
        })
        .detach();
    });
}

fn show(opened: Opened, cx: &mut App) {
    prepare(opened.settings.clone(), opened.looks.clone(), cx);
    backend::connect(opened, cx);
    app::actions::init(cx);
    let window = open_main_window(first_route(cx), DEFAULT_SIZE, cx);
    cx.spawn(async move |cx| {
        window.await.expect("open the main window");
        cx.update(|cx| {
            cx.activate(true);
            app::commands::scan_at_start(cx);
        });
    })
    .detach();
}

/// Without its library the app can only say why, and quit.
fn show_failure(error: &mm_app::Error, cx: &mut App) {
    tracing::error!(%error, "the library cannot be opened");
    let reason = backend::error_text(error);
    prepare(Settings::default(), Looks::default(), cx);
    cx.set_global(LibraryData::new(Arc::new(|_, _| None)));
    app::actions::init(cx);
    let window = open_main_window(Route::FirstRun, DEFAULT_SIZE, cx);
    cx.spawn(async move |cx| {
        let (handle, _) = window.await.expect("open the main window");
        let answer = handle.update(cx, |_, window, cx| {
            window.prompt(PromptLevel::Critical, t("start.failed"), Some(&reason), &[t("menu.quit")], cx)
        });
        if let Ok(answer) = answer {
            let _ = answer.await;
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Everything but the window, also for tests.
fn prepare_demo(link: &Link, cx: &mut App) {
    let settings = Settings { appearance: link.appearance.clone(), ..Settings::default() };
    let mut looks = Looks::default();
    looks.first = LibraryLook { layout: link.layout, order: Order { by: link.sort, reversed: false }, columns: None };
    looks.cover_width = link.cover_width.unwrap_or(looks.cover_width);
    prepare(settings, looks, cx);
    app::demo::install(link.appearance.language == UiLanguage::German, link.state.as_deref(), cx);
    app::actions::init(cx);
}

fn show_demo(link: Link, cx: &mut App) {
    prepare_demo(&link, cx);
    let window_size = link.window.map_or(DEFAULT_SIZE, |(width, height)| size(px(width), px(height)));
    let opened = open_main_window(link.route, window_size, cx);
    let (overlay, keys, draws_unasked) = (link.overlay, link.keys, link.draws_unasked);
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

/// What the data and the windows build on: fonts, settings with the language, theme, images, looks. In this order.
fn prepare(settings: Settings, looks: Looks, cx: &mut App) {
    let fonts = assets::FONTS.iter().map(|font| Cow::Borrowed(*font)).collect();
    cx.text_system().add_fonts(fonts).expect("the bundled fonts load");
    app::settings_model::init(settings, cx);
    ui::theme::apply(cx);
    ui::images::init(cx);
    cx.set_global(looks);
}

fn first_route(cx: &App) -> Route {
    LibraryData::global(cx).libraries().first().map_or(Route::FirstRun, |library| Route::library(library.id))
}
