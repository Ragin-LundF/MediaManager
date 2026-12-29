//! What runs in the background: the leader in the title bar and the list behind it.

mod button;
mod list;

use gpui_kit::component::popover::Popover;
use gpui_kit::{Anchor, App, Context, Styled as _, px};
use mm_domain::jobs::{JobKind, JobState};

use crate::app::i18n::{number, t, tr};
use crate::app::library_data::{Job, LibraryData};
use crate::ui::shell::Workspace;
use crate::ui::theme::theme;
use button::JobButton;
use list::activity;
pub use list::{cause_text, open as open_item};

/// The leader with the job that runs now. `None` while there are no jobs to show.
pub fn indicator(open: bool, wide: bool, cx: &mut Context<Workspace>) -> Option<Popover> {
    let jobs = LibraryData::global(cx).jobs();
    let current = jobs.iter().find(|job| job.progress.state == JobState::Running);
    if jobs.is_empty() {
        return None;
    }
    let label = current.map(|job| job_text(job, cx));
    let trigger = JobButton { percent: current.and_then(percent), label, wide, open };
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

/// What a job does, with the name of its library and of the folder that it is limited to.
pub fn job_text(job: &Job, cx: &App) -> String {
    let name = job.library.map_or("", |id| LibraryData::global(cx).name_of(id));
    match &job.folders[..] {
        [] => {}
        [folder] => {
            let folder = folder.path.file_name().unwrap_or(folder.path.as_os_str()).to_string_lossy();
            return tr("job.scan_folder", &[("folder", &folder), ("name", &name)]);
        }
        folders => return tr("job.scan_folders", &[("n", &number(folders.len())), ("name", &name)]),
    }
    let key = match job.progress.kind {
        JobKind::Scan => "job.scan",
        JobKind::Probe => "job.probe",
        JobKind::Scrape | JobKind::MatchMusic => "job.scrape",
        JobKind::Artwork => "job.artwork",
        JobKind::Trailers => "job.trailers",
        JobKind::Subtitles => "job.subtitles",
        JobKind::Ratings => "job.ratings",
        JobKind::Check => "job.check",
        JobKind::Change => "job.change",
        JobKind::Nfo => "job.nfo",
        // Leftovers of several libraries.
        JobKind::Trash if job.library.is_none() => "job.cleanup",
        JobKind::Trash => "job.trash",
        JobKind::Rename => "job.rename",
        JobKind::UndoRename => "job.undo_rename",
        JobKind::WriteTags => "job.write_tags",
        JobKind::RestoreTags => "job.restore_tags",
        JobKind::Sync => "job.sync",
        JobKind::ServerRefresh => "job.server_refresh",
        JobKind::Offline => "job.offline",
        JobKind::Command => "job.command",
    };
    tr(key, &[("name", &name)])
}

/// `None` while nobody knows how much there is to do.
pub fn percent(job: &Job) -> Option<u32> {
    let total = u64::from(job.progress.total?.max(1));
    Some(u32::try_from(u64::from(job.progress.done) * 100 / total).unwrap_or(100).min(100))
}

/// How long a job still takes, where it knows, or that it waits for a service.
pub fn time_left(job: &Job) -> Option<String> {
    if job.progress.is_paused {
        return Some(t("job.paused").to_owned());
    }
    let seconds = job.progress.seconds_left.filter(|_| job.progress.state == JobState::Running)?;
    Some(tr("job.time_left", &[("time", &time_text(seconds))]))
}

/// In whole minutes, at least one.
pub fn time_text(seconds: u32) -> String {
    let minutes = seconds.div_ceil(60).max(1);
    match (minutes / 60, minutes % 60) {
        (0, minutes) => tr("job.minutes", &[("m", &minutes)]),
        (hours, minutes) => tr("common.duration", &[("h", &hours), ("m", &minutes)]),
    }
}

/// How far a job is, in words.
pub fn state_text(job: &Job) -> String {
    let progress = &job.progress;
    let done = number(progress.done as usize);
    match progress.state {
        JobState::Running => match progress.total {
            Some(total) => tr("common.of", &[("a", &done), ("b", &number(total as usize))]),
            None if progress.kind == JobKind::Scan => tr("job.files_found", &[("n", &done)]),
            None => done,
        },
        JobState::Queued => t("job.queued").to_owned(),
        JobState::Done => t("job.done").to_owned(),
        JobState::Cancelled => t("job.cancelled").to_owned(),
        JobState::Failed => t("job.failed").to_owned(),
    }
}
