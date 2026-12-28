//! The first start: language and look, libraries, media servers.

use gpui_kit::{
    App, AppContext as _, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Styled as _, Window, div,
};

use crate::app::actions::OpenSettings;
use crate::app::i18n::t;
use crate::ui::shell::Page;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::empty;

/// B19 replaces this first sketch.
pub fn page(_: &mut Window, cx: &mut App) -> Page {
    let view = cx.new(|cx| FirstRun { focus: cx.focus_handle() });
    Page::new(&view, cx)
}

struct FirstRun {
    focus: FocusHandle,
}

impl Focusable for FirstRun {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for FirstRun {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let start = PushButton::new("start", t("firstrun.start"))
            .primary()
            .large()
            .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx))
            .into_any_element();
        div().debug_selector(|| "first-run".into()).track_focus(&self.focus).size_full().flex().child(empty(
            t("firstrun.title"),
            t("firstrun.text"),
            true,
            vec![start],
            cx,
        ))
    }
}
