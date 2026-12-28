//! What came of a rename.

use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use mm_domain::ids::LibraryId;
use mm_domain::jobs::{ErrorCode, JobState};
use mm_domain::rename::{RenameRun, RenameRunState};

use super::page::{Outcome, RenamePage};
use crate::app::actions::{Back, Go};
use crate::app::backend::code_text;
use crate::app::commands;
use crate::app::i18n::{number, t, tr};
use crate::app::route::Route;
use crate::ui::confirm::{Question, ask_plainly};
use crate::ui::jobs::open_item;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::counter;

pub fn waiting(text: &str, cx: &App) -> AnyElement {
    let theme = theme(cx);
    let text = text.to_owned();
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .text_color(theme.colors.text_muted)
        .child(text)
        .into_any_element()
}

/// What an undo does, and what it cannot do.
pub fn undo_text(run: &RenameRun) -> String {
    let text = tr("rename.undo_text", &[("n", &number(run.move_count as usize))]);
    if run.trash_count == 0 {
        return text;
    }
    format!("{text} {}", tr("rename.trash_stays", &[("n", &number(run.trash_count as usize))]))
}

pub fn done(library: LibraryId, outcome: &Outcome, cx: &mut Context<RenamePage>) -> Vec<AnyElement> {
    let theme = theme(cx);
    let failed = outcome.errors.iter().filter(|error| error.code != ErrorCode::NotTrashed).count();
    let heading = match outcome.state {
        JobState::Cancelled => t("rename.stopped"),
        _ if failed > 0 || outcome.state == JobState::Failed => t("rename.partly"),
        _ => t("rename.done"),
    };
    let summary = tr("rename.result", &[("n", &number(outcome.renamed)), ("m", &number(failed))]);
    let errors = outcome.errors.iter().enumerate().map(|(index, error)| {
        // The preview was made of files that have changed since.
        let cause = if error.code == ErrorCode::InvalidData { t("rename.changed") } else { code_text(error.code) };
        let open = error.item.map(|item| {
            PushButton::new(("open-failed", index), t("activity.open"))
                .quiet()
                .on_click(move |_, window, cx| open_item(item, Some(library), window, cx))
        });
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(4.))
            .border_b_1()
            .border_color(theme.colors.line)
            .child(div().w(px(260.)).truncate().child(error.label.clone()))
            .child(div().flex_1().min_w_0().text_color(theme.colors.error).child(cause))
            .children(open)
    });
    let body = div()
        .id("rename-result")
        .debug_selector(|| "rename-result".into())
        .flex()
        .flex_col()
        .flex_1()
        .overflow_y_scroll()
        .px(px(32.))
        .py(px(20.))
        .gap(px(8.))
        .child(
            div()
                .font_family(theme.font_title.clone())
                .font_weight(theme.title_weight)
                .text_size(theme.text.h2 * theme.title_scale)
                .child(theme.title_case(heading)),
        )
        .child(div().text_color(theme.colors.text_muted).child(summary))
        .children(errors);
    let undo =
        outcome.run.as_ref().filter(|run| run.state != RenameRunState::Undone).map(|run| (run.id, undo_text(run)));
    let undo = undo.map(|(run, text)| {
        PushButton::new("undo-rename", t("common.undo"))
            .with_icon("undo-2")
            .hint(commands::no_changes(library, cx))
            .on_click(move |_, window, cx| {
                let question = Question::new(t("rename.undo_title")).about(text.clone()).button(t("common.undo"));
                let answer = ask_plainly(question, window, cx);
                let undone = window.spawn(cx, async move |cx| {
                    if answer.await.is_some() {
                        let _ = cx.update(|window, cx| {
                            commands::undo_rename(run, cx);
                            window.dispatch_action(Box::new(Go(Route::RenameHistory)), cx);
                        });
                    }
                });
                undone.detach();
            })
    });
    let again = PushButton::new("preview-again", t("rename.again"))
        .quiet()
        .on_click(cx.listener(|page, _, _, cx| page.load(cx)));
    let close = PushButton::new("rename-close", t("rename.close"))
        .primary()
        .large()
        .on_click(|_, window, cx| window.dispatch_action(Box::new(Back), cx));
    let buttons = undo.map(gpui_kit::IntoElement::into_any_element).into_iter();
    let buttons = buttons.chain([again.into_any_element(), close.into_any_element()]).collect();
    vec![body.into_any_element(), counter("", buttons, cx).into_any_element()]
}
