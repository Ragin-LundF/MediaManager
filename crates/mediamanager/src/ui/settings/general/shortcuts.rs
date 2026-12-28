//! Shortcuts, read from the key bindings that are in force.

use gpui_kit::component::kbd::Kbd;
use gpui_kit::{Action, App, Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};

use crate::app::actions::{
    Back, ExtendRight, FolderUp, LargerCovers, NextLayout, OpenFilter, OpenLibrary, OpenPalette, OpenSettings, Primary,
    ScanLibrary, SelectAll, SmallerCovers, ToggleSelected,
};
use crate::ui::settings::row::SettingRow;
use crate::ui::widgets::controls::KeyHint;

/// Text key and what it does.
type Shortcut = (&'static str, fn() -> Box<dyn Action>);

pub const SHORTCUTS: [Shortcut; 14] = [
    ("shortcut.search", || Box::new(OpenPalette)),
    ("shortcut.library", || Box::new(OpenLibrary(0))),
    ("shortcut.scan", || Box::new(ScanLibrary)),
    ("shortcut.settings", || Box::new(OpenSettings)),
    ("shortcut.view", || Box::new(NextLayout)),
    ("shortcut.larger", || Box::new(LargerCovers)),
    ("shortcut.smaller", || Box::new(SmallerCovers)),
    ("shortcut.filter", || Box::new(OpenFilter)),
    ("shortcut.select", || Box::new(ToggleSelected)),
    ("shortcut.extend", || Box::new(ExtendRight)),
    ("shortcut.select_all", || Box::new(SelectAll)),
    ("shortcut.primary", || Box::new(Primary)),
    ("shortcut.back", || Box::new(Back)),
    ("shortcut.folder_up", || Box::new(FolderUp)),
];

pub struct ShortcutsPane;

impl Render for ShortcutsPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().children(SHORTCUTS.map(|(key, action)| {
            let keys = keys(&*action(), cx).into_iter().map(|key| KeyHint(key.into()));
            SettingRow::new(key).control(div().flex().gap(px(6.)).children(keys))
        }))
    }
}

/// Every key for an action, as printed on the keyboard.
pub fn keys(action: &dyn Action, cx: &App) -> Vec<String> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let mut keys: Vec<String> = keymap
        .bindings_for_action(action)
        .map(|binding| binding.keystrokes().iter().map(|key| Kbd::format(key.inner())).collect())
        .collect();
    keys.dedup();
    keys
}
