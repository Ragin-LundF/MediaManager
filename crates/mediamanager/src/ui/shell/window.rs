//! Opening the main window.

use gpui_kit::component::TitleBar;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, Pixels, Result, Size, Task, TitlebarOptions, WindowBounds,
    WindowOptions, point, px, size,
};

use crate::app::route::Route;
use crate::ui::shell::Workspace;
use crate::ui::theme;

pub const DEFAULT_SIZE: Size<Pixels> = size(px(1440.), px(920.));

/// The window shows `route` and is open once the task is done. Dropping the task cancels it.
pub fn open_main_window(
    route: Route,
    window_size: Size<Pixels>,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<Workspace>)>> {
    let bounds = Bounds::centered(None, window_size, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(1000.), px(700.))),
        // The app draws its own title bar around the native traffic lights; macOS uses the title for Mission Control.
        titlebar: Some(TitlebarOptions {
            title: Some("MediaManager".into()),
            traffic_light_position: Some(point(px(14.), px(19.))),
            ..TitleBar::title_bar_options()
        }),
        ..TitleBar::window_options()
    };
    gpui_kit::open_window(options, cx, |window, cx| {
        theme::follow_system(window);
        cx.new(|cx| Workspace::new(route, window, cx))
    })
}
