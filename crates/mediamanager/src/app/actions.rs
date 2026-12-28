//! App-wide actions with their shortcuts and menus.

use gpui_kit::{App, KeyBinding, Menu, MenuItem, actions};

use crate::app::i18n::t;

actions!(mediamanager, [Quit, CloseWindow, MinimizeWindow]);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-m", MinimizeWindow, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    // Deferred: during dispatch the window is leased and cannot be updated.
    cx.on_action(|_: &CloseWindow, cx| {
        cx.defer(|cx| {
            if let Some(window) = cx.active_window() {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            }
        });
    });
    cx.on_action(|_: &MinimizeWindow, cx| {
        cx.defer(|cx| {
            if let Some(window) = cx.active_window() {
                let _ = window.update(cx, |_, window, _| window.minimize_window());
            }
        });
    });
    set_menus(cx);
}

/// Call again after a language change.
pub fn set_menus(cx: &mut App) {
    cx.set_menus(vec![
        Menu { name: "MediaManager".into(), items: vec![MenuItem::action(t("menu.quit"), Quit)], disabled: false },
        Menu {
            name: t("menu.window").into(),
            items: vec![
                MenuItem::action(t("menu.minimize"), MinimizeWindow),
                MenuItem::action(t("menu.close_window"), CloseWindow),
            ],
            disabled: false,
        },
    ]);
}
