use std::rc::Rc;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::{App, IntoElement, SharedString, Styled as _, px};

use super::Segment;
use crate::ui::theme::theme;

/// One of many choices that exclude each other: a button with the current one that opens a menu. Without a current one
/// it shows `label`.
pub fn select(id: &'static str, label: &'static str, choices: Vec<Segment>, cx: &App) -> impl IntoElement + use<> {
    let theme = theme(cx);
    let current =
        choices.iter().find(|choice| choice.selected).map_or_else(|| label.into(), |choice| choice.label.clone());
    let accessible: SharedString = format!("{label}: {current}").into();
    let choices = Rc::new(choices);
    Button::new(id)
        .small()
        .h(px(32.))
        .flex_none()
        .text_size(theme.text.body)
        .rounded(theme.radius_control)
        .accessibility_label(accessible)
        .label(current)
        .dropdown_caret(true)
        .dropdown_menu(move |menu, _, _| {
            let menu = menu.scrollable(true).max_h(px(420.));
            (0..choices.len()).fold(menu, |menu, index| {
                let all = Rc::clone(&choices);
                let choice = &choices[index];
                menu.item(
                    PopupMenuItem::new(choice.label.clone())
                        .checked(choice.selected)
                        .on_click(move |_, window, cx| (all[index].on_choose)(window, cx)),
                )
            })
        })
}
