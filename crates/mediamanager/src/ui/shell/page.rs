//! What a feature hands to the frame.

use std::rc::Rc;

use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Window, div,
};

use crate::app::i18n::t;
use crate::ui::widgets::{crumb, empty};

/// A view that fills the main window below the title bar. Its root element must `track_focus` the handle of its
/// `Focusable`, or no shortcut reaches it. It handles the actions it needs with `on_action`; `Back`
/// only if it has something to take back first, and then calls `cx.propagate()`.
#[derive(Clone)]
pub struct Page {
    pub view: AnyView,
    /// Gets the focus when the page is shown.
    pub focus: FocusHandle,
    /// Unsaved changes ask here before another page takes the place.
    pub(super) guard: Option<Guard>,
}

/// Goes on with what was held up.
pub type GoOn = Rc<dyn Fn(&mut Window, &mut App)>;
type Guard = Rc<dyn Fn(GoOn, &mut Window, &mut App) -> bool>;

impl Page {
    pub fn new<V: Render + Focusable>(view: &Entity<V>, cx: &App) -> Self {
        Self { view: view.clone().into(), focus: view.focus_handle(cx), guard: None }
    }

    /// `may_leave` gives `true` when the page may go. Otherwise it asks the user, and calls the function it got once
    /// the page may go after all.
    pub fn guarded(mut self, may_leave: impl Fn(GoOn, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.guard = Some(Rc::new(may_leave));
        self
    }
}

struct Placeholder {
    title: &'static str,
    focus: FocusHandle,
}

/// Stands in for a page that is not built yet; `title` is a text key.
pub fn placeholder(title: &'static str, cx: &mut App) -> Page {
    let view = cx.new(|cx| Placeholder { title, focus: cx.focus_handle() });
    Page::new(&view, cx)
}

impl Focusable for Placeholder {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Placeholder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.title;
        div()
            .debug_selector(|| format!("page {title}"))
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .child(crumb(t("common.back")))
            .child(empty(t(title), t("common.not_built"), true, Vec::new(), cx))
    }
}
