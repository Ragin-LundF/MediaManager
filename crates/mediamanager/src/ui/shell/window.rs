//! Opening the main window.

use gpui_kit::component::TitleBar;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, Result, Task, TitlebarOptions, WindowBounds, WindowOptions,
    px, size,
};

use crate::ui::shell::Workspace;

/// The window is open once the task is done. Dropping the task cancels it.
pub fn open_main_window(cx: &mut App) -> Task<Result<(AnyWindowHandle, Entity<Workspace>)>> {
    let bounds = Bounds::centered(None, size(px(1440.), px(920.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(1000.), px(700.))),
        // The app draws its own title bar around the native traffic lights; macOS uses the title for Mission Control.
        titlebar: Some(TitlebarOptions { title: Some("MediaManager".into()), ..TitleBar::title_bar_options() }),
        ..TitleBar::window_options()
    };
    gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Workspace))
}
