use gpui_kit::component::Icon;
use gpui_kit::{Pixels, SharedString, Styled as _};

/// A Lucide icon or one of our own (`case`, `gap`, `box-set`, `sleeve`), in the colour of the text around it.
pub fn icon(name: &str, size: Pixels) -> Icon {
    Icon::empty().path(SharedString::from(format!("icons/{name}.svg"))).size(size).flex_none()
}
