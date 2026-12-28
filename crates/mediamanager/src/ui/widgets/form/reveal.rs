use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{FocusHandle, IntoElement, ScrollHandle, Styled as _, canvas, px};

/// Space between a revealed field and the edge.
const MARGIN: f32 = 24.;

/// Scrolls a form so that the field that gets the focus is on screen.
#[derive(Clone, Default)]
pub struct Reveal {
    pub scroll: ScrollHandle,
    last: Rc<RefCell<Option<FocusHandle>>>,
}

impl Reveal {
    /// Put it into the `relative` parent of the control with `focus`.
    pub fn watch(&self, focus: FocusHandle) -> impl IntoElement + use<> {
        let Self { scroll, last } = self.clone();
        canvas(
            move |bounds, window, cx| {
                if !focus.is_focused(window) || last.borrow().as_ref() == Some(&focus) {
                    return;
                }
                *last.borrow_mut() = Some(focus);
                let (visible, mut offset) = (scroll.bounds(), scroll.offset());
                let above = visible.top() + px(MARGIN) - bounds.top();
                let below = bounds.bottom() + px(MARGIN) - visible.bottom();
                if above > px(0.) {
                    offset.y = (offset.y + above).min(px(0.));
                } else if below > px(0.) {
                    offset.y -= below;
                } else {
                    return;
                }
                scroll.set_offset(offset);
                window.defer(cx, |window, _| window.refresh());
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }
}
