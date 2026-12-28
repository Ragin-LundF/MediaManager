use gpui_kit::component::switch::Switch;
use gpui_kit::{App, ElementId, SharedString};

use crate::ui::theme::theme;

/// An on/off switch without visible text; `label` is for screen readers. Add `on_change`.
pub fn toggle(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool, cx: &App) -> Switch {
    Switch::new(id).accessibility_label(label).checked(on).color(theme(cx).colors.ok)
}
