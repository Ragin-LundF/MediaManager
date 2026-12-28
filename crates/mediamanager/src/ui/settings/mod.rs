//! The settings, a window of their own. The first start uses the same parts.
//!
//! Every setting is a [`row::SettingRow`]; its text key is also what the search in [`groups`] knows it by.

mod commands;
mod connections;
mod edits;
mod general;
mod groups;
mod libraries;
mod row;
mod rules;
mod sources;
mod view;

pub use general::{language_choice, mode_choice, open_offline_buttons, theme_gallery};
pub use groups::Group;
#[cfg(test)]
pub use groups::Hit;
pub use libraries::{Added, NewLibrary, library_card};
pub use row::explanation;
pub use rules::{Scope, ServersPane};
pub use sources::{KeyField, TMDB, subtitle_language_choices};
pub use view::SettingsView;

use std::rc::Rc;

use gpui_kit::component::TitleBar;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, Global, Result, Task, TitlebarOptions, Window, WindowBounds,
    WindowOptions, point, px, size,
};

use mm_domain::ids::LibraryId;

use crate::app::i18n::t;

/// Where a button within the settings leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goal {
    Group(Group),
    /// The rules of one library.
    RulesOf(LibraryId),
}

type Show = Rc<dyn Fn(Goal, &mut Window, &mut App)>;

struct SettingsWindow(AnyWindowHandle);

impl Global for SettingsWindow {}

/// Brings the settings window to the front, or opens it.
pub fn open(cx: &mut App) {
    if let Some(open) = cx.try_global::<SettingsWindow>().map(|window| window.0) {
        // Deferred: this may run while the settings window itself handles the shortcut.
        cx.defer(move |cx| {
            if open.update(cx, |_, window, _| window.activate_window()).is_err() {
                cx.remove_global::<SettingsWindow>();
                show_window(cx);
            }
        });
        return;
    }
    show_window(cx);
}

fn show_window(cx: &mut App) {
    let opened = open_window(cx);
    cx.spawn(async move |cx| {
        if let Ok((handle, _)) = opened.await {
            cx.update(|cx| cx.set_global(SettingsWindow(handle)));
        }
    })
    .detach();
}

/// The window is open once the task is done.
pub fn open_window(cx: &mut App) -> Task<Result<(AnyWindowHandle, Entity<SettingsView>)>> {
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
    gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| SettingsView::new(window, cx)))
}
