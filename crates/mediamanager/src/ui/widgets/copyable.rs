use gpui_kit::{ClipboardItem, Div, IntoElement, ParentElement as _, SharedString, Styled as _, div, px};

use super::controls::PushButton;
use super::message::toast;
use crate::app::i18n::t;

/// `heading` with a button behind it that copies `name`, spelled as it is stored and not as the theme shows it.
pub fn copyable(id: &'static str, heading: impl IntoElement, name: impl Into<SharedString>) -> Div {
    let name = name.into();
    let copy = PushButton::icon(id, "copy", t("common.copy_title")).muted(true).on_click(move |_, window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(name.to_string()));
        toast(t("common.copied"), window, cx);
    });
    div().flex().flex_none().items_start().gap(px(6.)).child(div().min_w_0().child(heading)).child(copy)
}
