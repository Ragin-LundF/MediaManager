//! Past renames, newest first, with their undo. One of them can be opened to see all its names.

pub mod interrupted;
mod journal;
mod opened;

use std::collections::HashMap;

use gpui_kit::base::Button;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, Window, div, px, relative,
};
use mm_domain::ids::RenameRunId;
use mm_domain::jobs::{JobKind, JobState};
use mm_domain::rename::{RenameRun, RenameRunState};

use super::outcome::undo_text;
use super::tabs;
use crate::app::backend::{self, Backend, code_text, error_text};
use crate::app::commands;
use crate::app::i18n::{moment, number, t, tr};
use crate::app::library_data::{Job, LibraryData};
use crate::ui::music::TagRuns;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::{FocusArea as _, PushButton, focus_ring, icon};
use crate::ui::widgets::{confirm, crumb_with, empty};
use journal::Line;
use opened::Opened;

pub struct HistoryPage {
    /// `None` until they are loaded.
    runs: Option<Result<Vec<RenameRun>, SharedString>>,
    /// What stands for a run. They come one after the other.
    first: HashMap<RenameRunId, Line>,
    opened: Option<Opened>,
    /// Written tags of music.
    tags: Entity<TagRuns>,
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
            first: HashMap::new(),
            opened: None,
            tags: cx.new(|cx| TagRuns::new(None, cx)),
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
            let unknown = page.update(cx, |page, cx| {
                let known: &[RenameRun] = runs.as_deref().unwrap_or_default();
                let unknown = known.iter().filter(|run| !page.first.contains_key(&run.id));
                let unknown: Vec<_> = unknown.map(|run| (run.id, run.state)).collect();
                page.runs = Some(runs);
                cx.notify();
                unknown
            });
            // shortcut: reads whole journals for one line each, add a query for the first files if it gets slow.
            for (id, state) in unknown.unwrap_or_default() {
                let Ok(operations) = page.update(cx, |_, cx| backend::rename::operations(id, cx)) else { return };
                let Ok(operations) = operations.await else { continue };
                let first = cx.background_spawn(async move { journal::first(state, &operations) }).await;
                let _ = page.update(cx, |page, cx| {
                    page.first.extend(first.map(|first| (id, first)));
                    cx.notify();
                });
            }
        });
    }

    fn row(&self, run: &RenameRun, is_busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        let id = run.id;
        let title = heading(run, cx);
        let first = self.first.get(&id).map(|line| tr("rename.from_to", &[("from", &line.from), ("to", &line.to)]));
        let key = if run.title_count == 1 { "rename.run_one" } else { "rename.run" };
        let state = match run.state {
            RenameRunState::Finished => t("rename.state_done"),
            RenameRunState::Kept => t("rename.state_kept"),
            RenameRunState::Undone => t("rename.state_undone"),
            RenameRunState::Open if is_busy => t("rename.state_running"),
            RenameRunState::Open => t("rename.state_interrupted"),
        };
        let mut details = vec![
            tr(key, &[("n", &number(run.title_count as usize))]),
            tr("rename.moved", &[("n", &number(run.move_count as usize))]),
            state.to_owned(),
        ];
        if run.missing_count > 0 {
            details.push(tr("rename.missing", &[("n", &number(run.missing_count as usize))]));
        }
        let undo = undo_button(run, is_busy, cx);
        let opened = run.clone();
        let facts = Button::new(("open-run", u64::try_from(id.0).unwrap_or_default()))
            .debug_selector(move || format!("run {}", id.0))
            .accessibility_label(format!("{title}, {}", first.clone().unwrap_or_default()))
            .flex_1()
            .min_w_0()
            .justify_start()
            .gap(px(14.))
            .py(px(10.))
            .px(px(8.))
            .rounded(theme.radius_control)
            .hover(|style| style.bg(theme.colors.hover))
            .focus_visible(|style| style.shadow(focus_ring(&theme)))
            .child(icon("text-cursor-input", px(18.)).text_color(theme.colors.text_muted))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .line_height(relative(1.4))
                    .child(div().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(title))
                    .children(first.map(|first| div().max_w_full().truncate().child(first)))
                    .child(
                        div().text_size(theme.text.small).text_color(theme.colors.text_muted).child(details.join(", ")),
                    ),
            )
            .on_click(cx.listener(move |page, _, window, cx| page.open(opened.clone(), window, cx)));
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .py(px(4.))
            .border_b_1()
            .border_color(theme.colors.line)
            .child(facts)
            .children(undo)
            .into_any_element()
    }
}

/// "Movies, 2026-12-28 14:20"
fn heading(run: &RenameRun, cx: &App) -> String {
    let library = LibraryData::global(cx).library(run.library_id).map(|library| library.name.clone());
    library.into_iter().chain([moment(run.started)]).collect::<Vec<_>>().join(", ")
}

/// `None` for a run that is undone already.
fn undo_button(run: &RenameRun, is_busy: bool, cx: &App) -> Option<PushButton> {
    if run.state == RenameRunState::Undone {
        return None;
    }
    let (id, text) = (run.id, undo_text(run));
    Some(
        PushButton::new(("undo-run", u64::try_from(id.0).unwrap_or_default()), t("common.undo"))
            .with_icon("undo-2")
            .disabled(is_busy)
            .hint(commands::locked(cx))
            .on_click(move |_, window, cx| {
                confirm(
                    t("rename.undo_title"),
                    text.clone(),
                    t("common.undo"),
                    false,
                    move |_, cx| _ = commands::undo_rename(id, cx),
                    window,
                    cx,
                );
            }),
    )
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
            _ if let Some(opened) = &self.opened => self.opened_run(opened, is_busy, cx),
            None => div().flex_1().into_any_element(),
            Some(Err(text)) => empty(t("rename.failed"), text, false, vec![], cx).into_any_element(),
            Some(Ok(runs)) if runs.is_empty() && self.tags.read(cx).is_empty() => {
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
                        .children(runs.iter().map(|run| self.row(run, is_busy, cx)))
                        .child(self.tags.clone()),
                )
                .into_any_element(),
        };
        let crumb = if self.opened.is_some() { t("rename.history") } else { t("common.back") };
        div()
            .debug_selector(|| "history-page".into())
            .focus_area("history-page", t("rename.history"), &self.focus)
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(Self::back))
            .child(crumb_with(crumb, vec![tabs(true, cx).into_any_element()]))
            .child(content)
    }
}
