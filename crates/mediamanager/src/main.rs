//! `MediaManager`: a native desktop app for movie and TV collections, built with GPUI and gpui-component.

mod app;
mod assets;
mod cli;
mod failure;
mod svg;
mod ui;
#[cfg(test)]
mod ui_tests;

use std::borrow::Cow;
use std::process::ExitCode;
use std::time::Duration;

use gpui_kit::{App, AppContext as _, AsyncApp, px, size};
use mm_domain::settings::{Settings, UiLanguage};

use app::actions::{ExportList, OpenPalette, SaveView};
use app::backend::{self, Opened};
use app::demo::link::Link;
use app::library_data::LibraryData;
use app::library_look::{LibraryLook, Looks, Order};
use app::logbook::Logbook;
use app::route::Route;
use failure::Failure;
use ui::shell::window::{DEFAULT_SIZE, open_main_window};

fn main() -> ExitCode {
    let offline = match cli::start(std::env::args_os().skip(1)) {
        Ok(offline) => offline,
        Err(code) => return code,
    };
    let demo = if offline.is_none() { Link::from_env() } else { None };
    // An offline library leaves the data of the app alone, also its log.
    let data = (demo.is_none() && offline.is_none()).then(backend::data_folder);
    app::log::start(data.as_ref().and_then(|data| data.as_ref().ok()).cloned(), true);

    gpui_kit::application().with_assets(assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                backend::quit(cx);
            }
        })
        .detach();
        if let Some(link) = demo {
            show_demo(link, cx);
        }
        if let Some(folder) = offline {
            return show_when_open(backend::open_offline(folder), Failure::Offline, cx);
        }
        let folder = match data {
            Some(Ok(folder)) => folder,
            Some(Err(refused)) => return failure::show(Failure::Refused(refused), Settings::default(), cx),
            None => return,
        };
        let opening = backend::open(folder.clone());
        show_when_open(opening, |error| Failure::Unopened(error, folder), cx);
    });
    ExitCode::SUCCESS
}

fn show_when_open(
    opening: impl Future<Output = mm_app::Result<Opened>> + Send + 'static,
    failure: impl FnOnce(mm_app::Error) -> Failure + 'static,
    cx: &mut App,
) {
    let opened = cx.background_spawn(opening);
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| match opened {
            Ok(opened) => show(opened, cx),
            Err(error) => {
                tracing::error!(%error, "the library cannot be opened");
                failure::show(failure(error), Settings::default(), cx);
            }
        });
    })
    .detach();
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
            if app::commands::read_only(cx).is_some() {
                return;
            }
            backend::tell_restored(cx);
            app::commands::scan_at_start(cx);
            app::commands::resume_matches(cx);
            app::commands::scan_by_itself(cx);
            app::commands::refresh_servers(cx);
            app::commands::keep_offline_library(cx);
            app::commands::back_up_weekly(cx);
        });
    })
    .detach();
}

/// Everything but the window, also for tests.
fn prepare_demo(link: &Link, cx: &mut App) {
    // Their page is there only for those who allow it.
    let write_mp3_tags =
        matches!(link.route, app::route::Route::WriteTags(..)) || link.state.as_deref() == Some("tags");
    let settings = Settings { appearance: link.appearance.clone(), write_mp3_tags, ..Settings::default() };
    let mut looks = Looks::default();
    looks.first =
        LibraryLook { layout: link.layout, order: Order { by: link.sort, reversed: false }, ..LibraryLook::default() };
    looks.cover_width = link.cover_width.unwrap_or(looks.cover_width);
    prepare(settings, looks, cx);
    app::demo::install(link.appearance.language == UiLanguage::German, link.shows_music(), link.state.as_deref(), cx);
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
                    Some("export") => window.dispatch_action(Box::new(ExportList), cx),
                    Some("save") => window.dispatch_action(Box::new(SaveView), cx),
                    Some("confirm") => ui::confirm::open_demo(window, cx),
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
    cx.set_global(Logbook::default());
}

fn first_route(cx: &App) -> Route {
    LibraryData::global(cx).libraries().first().map_or(Route::FirstRun, |library| Route::library(library.id))
}
