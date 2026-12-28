//! The content of the main window.

use gpui_kit::component::{ActiveTheme as _, TitleBar, v_flex};
use gpui_kit::{Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Window, div};

use crate::app::i18n::t;

pub struct Workspace;

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex().size_full().bg(cx.theme().background).text_color(cx.theme().foreground).child(TitleBar::new()).child(
            div()
                .debug_selector(|| "empty-state".into())
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(t("shell.no_libraries")),
        )
    }
}
