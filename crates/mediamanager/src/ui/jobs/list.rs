//! The list behind the leader: every job with its progress, its problems and what can be done about them.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use mm_domain::ids::{ItemRef, JobId, LibraryId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind, JobState};

use super::{job_text, percent, state_text, time_left};
use crate::app::actions::{Go, ShowLog};
use crate::app::backend::{self, Backend, code_text, has_ended};
use crate::app::commands::{self, Command};
use crate::app::demo;
use crate::app::i18n::{number, t, tr};
use crate::app::library_data::{Job, LibraryData};
use crate::app::route::Route;
use crate::ui::theme::theme;
use crate::ui::user_commands;
use crate::ui::widgets::controls::{PushButton, icon};
use crate::ui::widgets::leader;

/// Problems of one job that are listed by name.
const SHOWN: usize = 20;

pub fn activity(cx: &App) -> gpui_kit::Stateful<gpui_kit::Div> {
    let theme = theme(cx);
    let jobs = LibraryData::global(cx).jobs();
    let count = jobs.len();
    let ended: Vec<JobId> = jobs.iter().filter(|job| has_ended(job)).map(|job| job.progress.id).collect();
    let clear = (!ended.is_empty()).then(|| {
        PushButton::new("clear-jobs", t("activity.clear"))
            .quiet()
            .on_click(move |_, _, cx| commands::dismiss_jobs(&ended, cx))
    });
    let log = PushButton::new("show-log", t("activity.log"))
        .quiet()
        .on_click(|_, window, cx| window.dispatch_action(Box::new(ShowLog), cx));
    div()
        .id("activity")
        .debug_selector(|| "activity".into())
        .flex()
        .flex_col()
        .max_h(px(520.))
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_family(theme.font_title.clone())
                        .font_weight(theme.title_weight)
                        .text_size(theme.text.h3 * theme.title_scale)
                        .child(theme.title_case(t("activity.title"))),
                )
                .child(div().flex().children(clear).child(log)),
        )
        .when(jobs.is_empty(), |list| list.child(div().py(px(10.)).child(t("activity.none"))))
        .children(jobs.iter().enumerate().map(|(index, job)| {
            job_row(job, cx).when(index + 1 < count, |row| row.border_b_1().border_color(theme.colors.line))
        }))
}

fn job_row(job: &Job, cx: &App) -> gpui_kit::Div {
    let theme = theme(cx);
    let progress = &job.progress;
    let mark = match progress.state {
        JobState::Running => leader(percent(job), cx).into_any_element(),
        JobState::Queued => leader(Some(0), cx).into_any_element(),
        JobState::Failed => icon("circle-alert", px(16.)).text_color(theme.colors.error).into_any_element(),
        JobState::Done => icon("circle-check", px(16.)).text_color(theme.colors.ok).into_any_element(),
        JobState::Cancelled => icon("x", px(16.)).text_color(theme.colors.text_muted).into_any_element(),
    };
    let state = state_text(job);
    // One trailer takes long enough to show how far it is.
    let current = progress.current.as_ref();
    let current = current.filter(|_| progress.kind == JobKind::Trailers && progress.state == JobState::Running);
    let detail = current.cloned().or_else(|| time_left(job));
    let state = detail.map_or(state.clone(), |detail| format!("{state} · {detail}"));
    let problems = (progress.error_count > 0).then(|| {
        tr(if progress.error_count == 1 { "job.error_one" } else { "job.errors" }, &[("n", &progress.error_count)])
    });
    // A scan can have hints, which do not count as problems.
    let has_hints = progress.kind == JobKind::Scan && has_ended(job);
    let errors = if progress.error_count > 0 || has_hints { errors(job, cx) } else { Vec::new() };
    let action = action(job, &errors, cx);
    let look_again = look_again(job, &errors, cx);
    let output = (progress.kind == JobKind::Command).then(|| user_commands::output_button(progress.id));
    let id = progress.id;
    let dismiss = has_ended(job).then(|| {
        PushButton::icon(("dismiss", u64::try_from(id.0).unwrap_or_default()), "x", t("activity.dismiss"))
            .on_click(move |_, _, cx| commands::dismiss_jobs(&[id], cx))
    });
    let hidden = errors.len().saturating_sub(SHOWN);
    div()
        .flex()
        .flex_none()
        .gap(px(10.))
        .py(px(10.))
        .child(div().flex().flex_none().justify_center().w(px(34.)).child(mark))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(job_text(job, cx)))
                                .child(
                                    div()
                                        .truncate()
                                        .text_color(theme.colors.text_muted)
                                        .child(problems.map_or(state.clone(), |found| format!("{state}, {found}"))),
                                ),
                        )
                        .children(look_again)
                        .children(output)
                        .children(action)
                        .children(dismiss),
                )
                .children(errors.iter().take(SHOWN).enumerate().map(|(index, error)| problem(job, index, error, cx)))
                .when(hidden > 0, |column| {
                    column.child(
                        div().text_color(theme.colors.text_muted).child(tr("job.more", &[("n", &number(hidden))])),
                    )
                }),
        )
}

fn errors(job: &Job, cx: &App) -> Vec<ItemError> {
    let id = job.progress.id;
    Backend::app(cx).map_or_else(|| demo::job_errors(id), |app| app.job_errors(id))
}

fn problem(job: &Job, index: usize, error: &ItemError, cx: &App) -> AnyElement {
    let theme = theme(cx);
    let library = job.library;
    let label = if error.label.is_empty() { job_text(job, cx) } else { error.label.clone() };
    let link = error.item.filter(|item| !matches!(item, ItemRef::MovieSet(_)) || library.is_some());
    let cause = cause_text(job, error);
    let color = if error.code.is_hint() { theme.colors.text_muted } else { theme.colors.error };
    let name = match link {
        Some(item) => PushButton::new(
            ("problem", u64::try_from(job.progress.id.0).unwrap_or_default() * 1000 + index as u64),
            label,
        )
        .quiet()
        .on_click(move |_, window, cx| open(item, library, window, cx))
        .into_any_element(),
        None => div().px(px(9.)).truncate().child(label).into_any_element(),
    };
    div()
        .debug_selector(move || format!("problem {index}"))
        .flex()
        .flex_col()
        .items_start()
        .child(name)
        .child(div().px(px(9.)).text_color(color).child(cause))
        .into_any_element()
}

/// Stop while it waits or runs, afterwards another try where one makes sense. Renames are tried again from their
/// preview only.
fn action(job: &Job, errors: &[ItemError], cx: &App) -> Option<PushButton> {
    let id = job.progress.id;
    let key = u64::try_from(id.0).unwrap_or_default();
    let state = job.progress.state;
    if !has_ended(job) {
        let stop = PushButton::new(("stop", key), t("activity.stop"));
        return Some(stop.on_click(move |_, _, cx| commands::cancel_job(id, cx)));
    }
    let library = job.library;
    let damaged: Vec<ItemRef> =
        errors.iter().filter(|error| is_damaged_nfo(job, error)).filter_map(|error| error.item).collect();
    if let Some(library) = library.filter(|_| !damaged.is_empty()) {
        return Some(replace(library, damaged, key, cx));
    }
    let items: Vec<ItemRef> = errors.iter().filter_map(|error| error.item).collect();
    let has_failed = state == JobState::Failed || !errors.is_empty();
    let (label, command) = match (job.progress.kind, library) {
        (JobKind::Scan, Some(library)) if state != JobState::Done => {
            let folders = job.folders.clone();
            let scan = if folders.is_empty() { Command::Scan(library) } else { Command::ScanFolders(library, folders) };
            ("job.retry", scan)
        }
        (JobKind::Artwork | JobKind::Ratings | JobKind::Scrape, _) if !items.is_empty() => {
            ("job.retry", Command::Retry(id))
        }
        // One that broke off has no items with problems.
        (JobKind::MatchMusic, _) if has_failed && Backend::app(cx).is_some_and(|app| app.retry_of(id).is_some()) => {
            ("job.retry", Command::Retry(id))
        }
        // A trailer picked by hand is picked again.
        (JobKind::Trailers | JobKind::Subtitles, _)
            if !items.is_empty() && Backend::app(cx).is_some_and(|app| app.retry_of(id).is_some()) =>
        {
            ("job.retry", Command::Retry(id))
        }
        (JobKind::Rename, Some(library)) if !items.is_empty() => {
            return Some(go("job.preview_again", key, Route::Rename(library, Some(items.into()))));
        }
        (JobKind::UndoRename, _) if has_failed => return Some(go("rename.history", key, Route::RenameHistory)),
        _ => return None,
    };
    let reason = commands::obstacle(&command, library?, cx);
    Some(
        PushButton::new(("retry", key), t(label))
            .hint(reason)
            .on_click(move |_, window, cx| commands::run(command.clone(), window, cx)),
    )
}

/// What was different from its preview stayed as it was; another try begins with a new preview.
fn look_again(job: &Job, errors: &[ItemError], cx: &App) -> Option<PushButton> {
    let is_work = matches!(job.progress.kind, JobKind::Nfo | JobKind::Change | JobKind::Trash);
    let has_changed = errors.iter().any(|error| error.code == ErrorCode::Changed);
    if !(has_ended(job) && is_work && has_changed) {
        return None;
    }
    let command = Command::Retry(job.progress.id);
    let button = PushButton::new(("retry", u64::try_from(job.progress.id.0).unwrap_or_default()), t("job.retry"));
    let button = button.hint(commands::obstacle(&command, job.library?, cx));
    Some(button.on_click(move |_, window, cx| commands::run(command.clone(), window, cx)))
}

/// What went wrong, in words.
pub fn cause_text(job: &Job, error: &ItemError) -> &'static str {
    match (job.progress.kind, error.code) {
        _ if is_damaged_nfo(job, error) => t("job.nfo_damaged"),
        (JobKind::Check, ErrorCode::Changed) => t("job.check_changed"),
        (JobKind::Trash, ErrorCode::Changed) if job.library.is_none() => t("job.cleanup_changed"),
        (JobKind::RestoreTags, ErrorCode::Changed) => t("job.restore_tags_changed"),
        (JobKind::RestoreTags, ErrorCode::NotFound) => t("job.restore_tags_missing"),
        _ => code_text(error.code),
    }
}

/// These jobs read nothing but the old NFO files.
fn is_damaged_nfo(job: &Job, error: &ItemError) -> bool {
    error.code == ErrorCode::InvalidData && matches!(job.progress.kind, JobKind::Nfo | JobKind::Change)
}

/// Writes NFO files over damaged ones.
fn replace(library: LibraryId, items: Vec<ItemRef>, key: u64, cx: &App) -> PushButton {
    let command = Command::ReplaceNfo(library, items);
    PushButton::new(("replace", key), t("job.replace_nfo"))
        .hint(commands::obstacle(&command, library, cx))
        .on_click(move |_, window, cx| commands::run(command.clone(), window, cx))
}

fn go(label: &'static str, key: u64, route: Route) -> PushButton {
    PushButton::new(("go", key), t(label))
        .on_click(move |_, window, cx| window.dispatch_action(Box::new(Go(route.clone())), cx))
}

/// The page of the title that `item` belongs to.
pub fn open(item: ItemRef, library: Option<LibraryId>, window: &mut Window, cx: &mut App) {
    let route = match item {
        ItemRef::Movie(id) => Some(Route::Movie(id)),
        ItemRef::Show(id) => Some(Route::Show(id)),
        ItemRef::MovieSet(id) => library.map(|library| Route::Set(library, id)),
        ItemRef::Season(_) | ItemRef::Episode(_) => None,
        ItemRef::Artist(id) => Some(Route::Artist(id)),
        ItemRef::Album(id) => Some(Route::Album(id)),
        // Jobs report the album.
        ItemRef::Track(_) => return,
    };
    if let Some(route) = route {
        window.dispatch_action(Box::new(Go(route)), cx);
        return;
    }
    let show = backend::show_of(item, cx);
    window
        .spawn(cx, async move |cx| {
            if let Ok(Some(show)) = show.await {
                let _ = cx.update(|window, cx| window.dispatch_action(Box::new(Go(Route::Show(show))), cx));
            }
        })
        .detach();
}
