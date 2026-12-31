use gpui_kit::{
    Div, ElementId, FocusHandle, InteractiveElement as _, Role, SharedString, Stateful, StatefulInteractiveElement as _,
};

/// For what takes the keyboard as a whole: a page, a list, a dialog.
pub trait FocusArea {
    /// `name` is what a screen reader says when `focus` gets the keyboard; without it, it reads out the whole window.
    fn focus_area(self, id: impl Into<ElementId>, name: impl Into<SharedString>, focus: &FocusHandle) -> Stateful<Div>;
}

impl FocusArea for Div {
    fn focus_area(self, id: impl Into<ElementId>, name: impl Into<SharedString>, focus: &FocusHandle) -> Stateful<Div> {
        self.id(id).role(Role::Group).aria_label(name).track_focus(focus)
    }
}
