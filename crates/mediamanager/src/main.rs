//! `MediaManager`: a native desktop app for movie and TV collections, built with GPUI and gpui-component.

mod app;
mod assets;
mod ui;
#[cfg(test)]
mod ui_tests;

use mm_domain::settings::Settings;

fn main() {
    let filter = tracing_subscriber::EnvFilter::try_from_env("MEDIAMANAGER_LOG").unwrap_or_else(|_| "warn".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).init();

    gpui_kit::application().with_assets(assets::Assets).run(|cx| {
        gpui_kit::init(cx);
        app::settings_model::init(Settings::default(), cx);
        app::actions::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let opened = ui::shell::window::open_main_window(cx);
        cx.spawn(async move |cx| {
            opened.await.expect("open the main window");
            cx.update(|cx| cx.activate(true));
        })
        .detach();
    });
}
