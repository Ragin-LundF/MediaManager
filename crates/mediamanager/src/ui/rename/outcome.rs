//! While a rename runs, and what came of it.

use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use mm_domain::ids::{JobId, LibraryId};
use mm_domain::jobs::{ErrorCode, JobState};
use mm_domain::rename::RenameRunState;

use super::page::{Outcome, RenamePage};
use crate::app::actions::{Back, Go};
use crate::app::backend::code_text;
use crate::app::commands;
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::ui::jobs::open_item;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;
use crate::ui::widgets::{counter, leader};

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

/// Progress of the running job, with the way to stop it.
pub fn running(job: JobId, cx: &mut Context<RenamePage>) -> Vec<AnyElement> {
    let progress = LibraryData::global(cx).jobs().iter().find(|known| known.progress.id == job);
    let (done, total) = progress.map_or((0, 0), |known| (known.progress.done, known.progress.total.unwrap_or(0)));
    let current = progress.and_then(|known| known.progress.current.clone()).unwrap_or_default();
    let percent = u64::from(done) * 100 / u64::from(total.max(1));
    let counted = tr("common.of", &[("a", &number(done as usize)), ("b", &number(total as usize))]);
    let theme = theme(cx);
    let body = div()
        .debug_selector(|| "rename-running".into())
        .flex()
        .flex_col()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .child(leader(u32::try_from(percent).unwrap_or(100), cx))
        .child(div().font_weight(gpui_kit::FontWeight::BOLD).child(counted))
        .child(div().max_w(px(520.)).truncate().text_color(theme.colors.text_muted).child(current));
    let stop = PushButton::new("stop-rename", t("activity.stop"))
        .large()
        .on_click(move |_, _, cx| commands::cancel_job(job, cx));
    vec![body.into_any_element(), counter(t("rename.running"), vec![stop.into_any_element()], cx).into_any_element()]
}

pub fn done(library: LibraryId, outcome: &Outcome, cx: &mut Context<RenamePage>) -> Vec<AnyElement> {
    let theme = theme(cx);
    let failed = outcome.errors.len();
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
    let undo = outcome.run.as_ref().filter(|run| run.state != RenameRunState::Undone).map(|run| run.id);
    let undo = undo.map(|run| {
        PushButton::new("undo-rename", t("common.undo"))
            .with_icon("undo-2")
            .hint(commands::no_changes(library, cx))
            .on_click(move |_, window, cx| {
                commands::undo_rename(run, cx);
                window.dispatch_action(Box::new(Go(Route::RenameHistory)), cx);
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
