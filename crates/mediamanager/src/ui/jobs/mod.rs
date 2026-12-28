//! What runs in the background: the leader in the title bar and the list behind it.

mod button;

use gpui_kit::component::popover::Popover;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _, div,
    px,
};
use mm_domain::jobs::{JobKind, JobState};

use crate::app::i18n::{number, t, tr};
use crate::app::library_data::{Job, LibraryData};
use crate::ui::shell::Workspace;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::icon;
use crate::ui::widgets::leader;
use button::JobButton;

/// The leader with the job that runs now. `None` while there are no jobs to show.
pub fn indicator(open: bool, wide: bool, cx: &mut Context<Workspace>) -> Option<Popover> {
    let jobs = LibraryData::global(cx).jobs();
    let current = jobs.iter().find(|job| job.progress.state == JobState::Running);
    if jobs.is_empty() {
        return None;
    }
    let label = current.map(|job| job_text(job, cx));
    let trigger = JobButton { percent: current.map(percent), label, wide, open };
    let workspace = cx.entity();
    let theme = theme(cx);
    let popover = Popover::new("activity")
        .anchor(Anchor::TopRight)
        .open(open)
        .on_open_change(move |open, window, cx| {
            workspace.update(cx, |workspace, cx| workspace.set_activity_open(*open, window, cx));
        })
        .trigger(trigger)
        .w(px(400.))
        .p(px(16.))
        .rounded(theme.radius_panel)
        .border_color(theme.colors.line_strong)
        .shadow(theme.shadow_pop.clone())
        .content(|_, _, cx| activity(cx));
    Some(popover)
}

fn activity(cx: &App) -> gpui_kit::Div {
    let theme = theme(cx);
    let jobs = LibraryData::global(cx).jobs();
    let count = jobs.len();
    div()
        .debug_selector(|| "activity".into())
        .flex()
        .flex_col()
        .child(
            div()
                .font_family(theme.font_title.clone())
                .font_weight(theme.title_weight)
                .text_size(theme.text.h3 * theme.title_scale)
                .child(theme.title_case(t("activity.title"))),
        )
        .children(jobs.iter().enumerate().map(|(index, job)| {
            job_row(job, cx).when(index + 1 < count, |row| row.border_b_1().border_color(theme.colors.line))
        }))
}

/// B18 adds the buttons to stop a job and to see its problems.
fn job_row(job: &Job, cx: &App) -> gpui_kit::Div {
    let theme = theme(cx);
    let progress = &job.progress;
    let mark = match progress.state {
        JobState::Running | JobState::Queued => leader(percent(job), cx).into_any_element(),
        JobState::Failed => icon("circle-alert", px(16.)).text_color(theme.colors.error).into_any_element(),
        JobState::Done => icon("circle-check", px(16.)).text_color(theme.colors.ok).into_any_element(),
        JobState::Cancelled => icon("x", px(16.)).text_color(theme.colors.text_muted).into_any_element(),
    };
    let state = match progress.state {
        JobState::Running => match progress.total {
            Some(total) => tr("common.of", &[("a", &number(progress.done as usize)), ("b", &number(total as usize))]),
            None => number(progress.done as usize),
        },
        JobState::Queued => t("job.queued").to_owned(),
        JobState::Done => t("job.done").to_owned(),
        JobState::Cancelled => t("job.cancelled").to_owned(),
        JobState::Failed => t("job.failed").to_owned(),
    };
    let problems = (progress.error_count > 0).then(|| tr("job.errors", &[("n", &progress.error_count)]));
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .py(px(10.))
        .child(div().flex().flex_none().justify_center().w(px(34.)).child(mark))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(job_text(job, cx)))
                .child(
                    div()
                        .text_color(theme.colors.text_muted)
                        .child(problems.map_or(state.clone(), |problems| format!("{state}, {problems}"))),
                ),
        )
}

/// What a job does, with the name of its library.
pub fn job_text(job: &Job, cx: &App) -> String {
    let name = job.library.and_then(|id| LibraryData::global(cx).library(id)).map_or("", |library| &library.name);
    let key = match job.progress.kind {
        JobKind::Scan => "job.scan",
        JobKind::Probe => "job.probe",
        JobKind::Scrape => "job.scrape",
        JobKind::Artwork => "job.artwork",
        JobKind::Rename => "job.rename",
        JobKind::UndoRename => "job.undo_rename",
    };
    tr(key, &[("name", &name)])
}

fn percent(job: &Job) -> u32 {
    let total = u64::from(job.progress.total.unwrap_or_default().max(1));
    u32::try_from(u64::from(job.progress.done) * 100 / total).unwrap_or(100).min(100)
}
