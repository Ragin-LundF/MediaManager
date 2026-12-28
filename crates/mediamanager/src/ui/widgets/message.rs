//! Short news at the bottom left, and questions before something serious.

use std::rc::Rc;

use gpui_kit::base::Button;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::dialog::DialogButtonProps;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _};
use gpui_kit::{
    App, Div, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString, Styled as _,
    Window, div, px,
};

use crate::app::i18n::t;
use crate::app::logbook::Logbook;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;

/// One at a time: a newer one replaces the last.
struct Toast;

pub type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;

pub fn toast(text: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    show(text.into(), false, None, window, cx);
}

/// [`toast`] for what did not work: the log marks it as a problem.
pub fn toast_problem(text: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    show(text.into(), true, None, window, cx);
}

/// For news that belong to no click: shows them in the main window.
pub fn toast_anywhere(text: impl Into<SharedString>, cx: &mut App) {
    show_anywhere(text.into(), false, None, cx);
}

/// [`toast_problem`] for news that belong to no click.
pub fn problem_anywhere(text: impl Into<SharedString>, cx: &mut App) {
    show_anywhere(text.into(), true, None, cx);
}

/// [`toast_with_undo`] for work that outlived its page.
pub fn undo_anywhere(text: impl Into<SharedString>, on_undo: impl Fn(&mut Window, &mut App) + 'static, cx: &mut App) {
    show_anywhere(text.into(), false, Some(Rc::new(on_undo)), cx);
}

fn show_anywhere(text: SharedString, is_problem: bool, on_undo: Option<OnClick>, cx: &mut App) {
    // Deferred: a window may be in use right now.
    cx.defer(move |cx| {
        if let Some(window) = cx.windows().first() {
            let _ = window.update(cx, |_, window, cx| show(text, is_problem, on_undo, window, cx));
        }
    });
}

/// Offers to take the action back for as long as the message is shown.
pub fn toast_with_undo(
    text: impl Into<SharedString>,
    on_undo: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    show(text.into(), false, Some(Rc::new(on_undo)), window, cx);
}

fn show(text: SharedString, is_problem: bool, on_undo: Option<OnClick>, window: &mut Window, cx: &mut App) {
    Logbook::note(text.to_string(), is_problem, cx);
    let theme = theme(cx);
    let note = Notification::new()
        .id::<Toast>()
        .closable(false)
        .w_auto()
        .bg(theme.colors.text)
        .text_color(theme.colors.bg)
        .border_color(theme.colors.text)
        .rounded(theme.radius_panel)
        .shadow(theme.shadow_pop.clone())
        .content(move |_, _, cx| {
            let undo = on_undo.clone().map(|on_undo| {
                Button::new("undo-toast")
                    .debug_selector(|| "undo-toast".into())
                    .p(px(6.))
                    .font_weight(FontWeight::BOLD)
                    .underline()
                    .focus_visible(|style| style.bg(cx.theme().accent))
                    .child(t("common.undo"))
                    .on_click(cx.listener(move |note, _, window, cx| {
                        on_undo(window, cx);
                        note.dismiss(window, cx);
                    }))
            });
            div()
                .debug_selector(|| "toast".into())
                .flex()
                .items_center()
                .gap(px(14.))
                .font_weight(FontWeight::MEDIUM)
                // Long texts wrap.
                .child(div().flex_1().min_w_0().child(text.clone()))
                .children(undo)
                .into_any_element()
        });
    window.push_notification(note, cx);
}

/// Asks before `on_confirm`. `button` says what happens, never "OK"; `danger` marks what cannot be undone.
pub fn confirm(
    title: impl Into<SharedString>,
    text: impl Into<SharedString>,
    button: impl Into<SharedString>,
    danger: bool,
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let (title, text, button) = (title.into(), text.into(), button.into());
    let on_confirm = Rc::new(on_confirm);
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let on_confirm = Rc::clone(&on_confirm);
        let variant = if danger { ButtonVariant::Danger } else { ButtonVariant::Primary };
        let buttons = DialogButtonProps::default()
            .ok_text(button.clone())
            .cancel_text(t("common.cancel"))
            .show_cancel(true)
            .ok_variant(variant);
        dialog.title(title.clone()).description(text.clone()).button_props(buttons).on_ok(move |_, window, cx| {
            on_confirm(window, cx);
            true
        })
    });
}

/// Asks what happens to changes before their page is left. Closing the question stays on the page.
pub fn ask_to_save(
    on_save: impl Fn(&mut Window, &mut App) + 'static,
    on_discard: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let (on_save, on_discard): (OnClick, OnClick) = (Rc::new(on_save), Rc::new(on_discard));
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let buttons = choices()
            .child(choice("discard", t("form.discard"), &on_discard).quiet())
            .child(choice("keep", t("form.keep_editing"), &nothing()))
            .child(choice("save", t("common.save"), &on_save).primary());
        dialog.title(t("form.leave")).description(t("form.leave_text")).footer(buttons)
    });
}

/// Asks before a title is forgotten that the next scan brings back, and offers what lasts.
pub fn ask_to_remove(
    title: impl Into<SharedString>,
    on_remove: impl Fn(&mut Window, &mut App) + 'static,
    on_hide: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let title = title.into();
    let (on_remove, on_hide): (OnClick, OnClick) = (Rc::new(on_remove), Rc::new(on_hide));
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let buttons = choices()
            .child(choice("cancel", t("common.cancel"), &nothing()).quiet())
            .child(choice("remove", t("movie.remove_do"), &on_remove))
            .child(choice("hide", t("bulk.hide"), &on_hide).primary());
        dialog.title(title.clone()).description(t("movie.remove_text")).footer(buttons)
    });
}

fn nothing() -> OnClick {
    Rc::new(|_, _| {})
}

/// The buttons of a question with more than one answer.
pub fn choices() -> Div {
    div().flex().w_full().justify_end().gap(px(8.))
}

/// Closes the question and acts.
pub fn choice(id: &'static str, text: &'static str, action: &OnClick) -> PushButton {
    let action = Rc::clone(action);
    PushButton::new(id, text).on_click(move |_, window, cx| {
        window.close_dialog(cx);
        action(window, cx);
    })
}
