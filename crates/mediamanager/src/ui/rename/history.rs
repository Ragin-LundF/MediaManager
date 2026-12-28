//! Past renames, newest first, with their undo.

use gpui_kit::{
    AnyElement, App, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px,
};
use mm_domain::jobs::{JobKind, JobState};
use mm_domain::rename::{RenameRun, RenameRunState};

use super::tabs;
use crate::app::backend::{self, Backend, code_text, error_text};
use crate::app::commands;
use crate::app::i18n::{date, number, t, tr};
use crate::app::library_data::{Job, LibraryData};
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{PushButton, icon};
use crate::ui::widgets::{confirm, crumb_with, empty};

pub struct HistoryPage {
    /// `None` until they are loaded.
    runs: Option<Result<Vec<RenameRun>, SharedString>>,
    /// The rename jobs and their states at the last load; a change means the history may be different.
    jobs: Vec<(Job, JobState)>,
    focus: FocusHandle,
    loading: Task<()>,
    _subscription: Subscription,
}

impl HistoryPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe_global::<LibraryData>(|page, cx| {
            let jobs = rename_jobs(cx);
            let same = |(a, b): (&(Job, JobState), &(Job, JobState))| a.0.progress.id == b.0.progress.id && a.1 == b.1;
            if jobs.len() != page.jobs.len() || !jobs.iter().zip(&page.jobs).all(same) {
                page.jobs = jobs;
                page.load(cx);
            }
            cx.notify();
        });
        let mut page = Self {
            runs: None,
            jobs: rename_jobs(cx),
            focus: cx.focus_handle(),
            loading: Task::ready(()),
            _subscription: subscription,
        };
        page.load(cx);
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let runs = backend::rename::runs(cx);
        self.loading = cx.spawn(async move |page, cx| {
            let runs = runs.await.map_err(|error| error_text(&error).into());
            let _ = page.update(cx, |page, cx| {
                page.runs = Some(runs);
                cx.notify();
            });
        });
    }

    fn row(run: &RenameRun, is_busy: bool, cx: &App) -> AnyElement {
        let theme = theme(cx);
        let key = if run.title_count == 1 { "rename.run_one" } else { "rename.run" };
        let state = match run.state {
            RenameRunState::Finished => t("rename.state_done"),
            RenameRunState::Kept => t("rename.state_kept"),
            RenameRunState::Undone => t("rename.state_undone"),
            RenameRunState::Open if is_busy => t("rename.state_running"),
            RenameRunState::Open => t("rename.state_interrupted"),
        };
        let id = run.id;
        let count = run.move_count;
        let library = LibraryData::global(cx).library(run.library_id);
        let details = [
            library.map(|library| library.name.clone()),
            Some(date(run.started)),
            Some(tr("rename.moved", &[("n", &number(count as usize))])),
            Some(state.to_owned()),
        ];
        let details: Vec<String> = details.into_iter().flatten().collect();
        let undo = PushButton::new(("undo-run", u64::try_from(id.0).unwrap_or_default()), t("common.undo"))
            .with_icon("undo-2")
            .disabled(is_busy)
            .hint(Backend::app(cx).is_none().then(|| t("command.demo")))
            .on_click(move |_, window, cx| {
                confirm(
                    t("rename.undo_title"),
                    tr("rename.undo_text", &[("n", &number(count as usize))]),
                    t("common.undo"),
                    false,
                    move |_, cx| _ = commands::undo_rename(id, cx),
                    window,
                    cx,
                );
            });
        div()
            .debug_selector(move || format!("run {}", id.0))
            .flex()
            .items_center()
            .gap(px(14.))
            .py(px(12.))
            .border_b_1()
            .border_color(theme.colors.line)
            .child(icon("text-cursor-input", px(18.)).text_color(theme.colors.text_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(tr(key, &[("n", &number(run.title_count as usize))])),
                    )
                    .child(div().text_color(theme.colors.text_muted).child(details.join(", "))),
            )
            .children((run.state != RenameRunState::Undone).then_some(undo))
            .into_any_element()
    }
}

fn rename_jobs(cx: &App) -> Vec<(Job, JobState)> {
    let jobs = LibraryData::global(cx).jobs().iter();
    let jobs = jobs.filter(|job| matches!(job.progress.kind, JobKind::Rename | JobKind::UndoRename));
    jobs.map(|job| (job.clone(), job.progress.state)).collect()
}

/// What the last undos could not take back.
fn problems(cx: &App) -> Vec<AnyElement> {
    let Some(app) = Backend::app(cx) else { return Vec::new() };
    let theme = theme(cx);
    let jobs = LibraryData::global(cx).jobs().iter();
    let jobs = jobs.filter(|job| job.progress.kind == JobKind::UndoRename && job.progress.error_count > 0);
    let errors = jobs.flat_map(|job| app.job_errors(job.progress.id));
    errors
        .map(|error| {
            div()
                .debug_selector(|| "not-undone".into())
                .py(px(4.))
                .text_color(theme.colors.error)
                .child(tr("rename.not_undone", &[("name", &error.label), ("cause", &code_text(error.code))]))
                .into_any_element()
        })
        .collect()
}

impl Focusable for HistoryPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for HistoryPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl gpui_kit::IntoElement {
        let is_busy = self.jobs.iter().any(|(_, state)| matches!(state, JobState::Queued | JobState::Running));
        let content = match &self.runs {
            None => div().flex_1().into_any_element(),
            Some(Err(text)) => empty(t("rename.failed"), text, false, vec![], cx).into_any_element(),
            Some(Ok(runs)) if runs.is_empty() => {
                empty(t("rename.no_history"), t("rename.no_history_text"), false, vec![], cx).into_any_element()
            }
            Some(Ok(runs)) => div()
                .id("history")
                .flex_1()
                .overflow_y_scroll()
                .child(
                    div()
                        .mx_auto()
                        .max_w(px(820.))
                        .px(px(24.))
                        .py(px(8.))
                        .children(problems(cx))
                        .children(runs.iter().map(|run| Self::row(run, is_busy, cx))),
                )
                .into_any_element(),
        };
        div()
            .debug_selector(|| "history-page".into())
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .child(crumb_with(t("common.back"), vec![tabs(true, cx).into_any_element()]))
            .child(content)
    }
}
