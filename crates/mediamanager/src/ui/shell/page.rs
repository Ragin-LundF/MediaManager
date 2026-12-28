//! What a feature hands to the frame.

use std::rc::Rc;

use gpui_kit::{AnyView, App, Entity, FocusHandle, Focusable, Render, Window};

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
