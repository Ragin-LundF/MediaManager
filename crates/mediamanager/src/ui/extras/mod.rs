//! Dialogs to pick one trailer or one subtitle. What is only missing comes through `app/commands.rs`.

mod subtitle;
mod trailer;

use std::cell::Cell;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogContent;
use gpui_kit::{
    AnyElement, App, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px, relative,
};
use mm_app::Error;
use mm_domain::ids::LibraryId;
use mm_domain::jobs::ErrorCode;

use crate::app::backend::error_text;
use crate::app::commands;
use crate::app::i18n::t;
use crate::ui::theme::theme;
use crate::ui::widgets::choices;
use crate::ui::widgets::controls::PushButton;

pub use subtitle::open as pick_subtitle;
pub use trailer::open as pick_trailer;

/// A list of things of which one is taken.
trait Picker: Render {
    fn library(&self) -> LibraryId;

    /// Of the dialog itself: Enter confirms, instead of pressing the first button.
    fn focus(&self) -> &FocusHandle;

    fn has_pick(&self) -> bool;

    /// Asks for what is about to happen to files, and does it.
    fn take(&self, window: &mut Window, cx: &mut App);
}

fn open<V: Picker>(view: Entity<V>, title: String, button: &'static str, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let is_first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if is_first.replace(false) {
            view.read(cx).focus().clone().focus(window, cx);
        }
        let (on_enter, on_click, content) = (view.clone(), view.clone(), view.clone());
        let picker = view.read(cx);
        let blocked = commands::no_changes(picker.library(), cx);
        let can_take = blocked.is_none() && picker.has_pick();
        let take = PushButton::new("take", button).primary().disabled(!picker.has_pick()).hint(blocked);
        let buttons = choices()
            .child(PushButton::new("cancel", t("common.cancel")).on_click(|_, window, cx| window.close_dialog(cx)))
            .child(take.on_click(move |_, window, cx| {
                window.close_dialog(cx);
                on_click.update(cx, |view, cx| view.take(window, cx));
            }));
        dialog
            .w(px(620.))
            .rounded(theme(cx).radius_panel)
            .title(title.clone())
            .footer(buttons)
            .on_ok(move |_, window, cx| {
                if can_take {
                    on_enter.update(cx, |view, cx| view.take(window, cx));
                }
                can_take
            })
            .content(move |body: DialogContent, _, _| body.child(content.clone()))
    });
}

fn list(rows: impl IntoIterator<Item = impl IntoElement>) -> AnyElement {
    div().id("picks").max_h(px(420.)).overflow_y_scroll().flex().flex_col().children(rows).into_any_element()
}

fn muted(text: impl Into<SharedString>, cx: &App) -> gpui_kit::Div {
    div().text_color(theme(cx).colors.text_muted).line_height(relative(1.5)).child(text.into())
}

/// Like [`error_text`]; about `OpenSubtitles.com`, which needs more than a key.
pub fn subtitle_error(error: &Error) -> String {
    match error {
        Error::Provider(error) if error.code() == ErrorCode::Unauthorized => t("subtitle.check_account").to_owned(),
        _ => error_text(error),
    }
}
