//! Does what a call asks for, one library after the other, and writes what happened or would happen.

use std::collections::HashMap;
use std::fmt::Display;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use gpui_kit::block_on;
use mm_app::{App, FileChangeKind, Files, Result, ScrapeOptions, WritePreview};
use mm_domain::ids::ItemRef;
use mm_domain::jobs::{JobKind, JobState};
use mm_domain::library::{Library, LibraryKind};
use mm_domain::rename::{RenameOperation, RenamePlan};
use mm_domain::rows::AttentionFlag;

use super::arguments::{Request, Work};
use crate::app::backend::{code_text, error_text};
use crate::app::i18n::{number, t, tr};
use crate::ui::confirm::kind_name;
use crate::ui::rename::reason_key;

const POLL: Duration = Duration::from_millis(20);

/// How a call ended; the worst of all libraries counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum End {
    Fine,
    /// Something did not work for single titles.
    Problems,
    Failed,
    Misused,
    InUse,
    /// By a signal.
    Stopped,
}

impl End {
    pub fn code(self) -> ExitCode {
        ExitCode::from(match self {
            Self::Fine => 0,
            Self::Failed => 1,
            Self::Misused => 2,
            Self::Problems => 3,
            Self::InUse => 4,
            // As shells say it for Ctrl-C.
            Self::Stopped => 130,
        })
    }
}

pub struct Console {
    pub output: Box<dyn Write>,
    pub problems: Box<dyn Write>,
}

impl Console {
    /// One line. Names of files must not add lines or steer the terminal. Nobody has to read it.
    fn say(&mut self, parts: &[&dyn Display]) {
        let parts: Vec<String> = parts.iter().map(|part| plain(&part.to_string())).collect();
        let _ = writeln!(self.output, "{}", parts.join("\t"));
    }

    pub fn problem(&mut self, text: &str) {
        let _ = writeln!(self.problems, "{}", plain(text));
    }
}

pub fn plain(text: &str) -> String {
    // Signs for the direction of writing could show another name than the real one.
    let is_direction =
        |sign| matches!(sign, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    text.replace(|sign: char| sign.is_control() || is_direction(sign), "\u{fffd}")
}

pub fn run(app: &App, request: &Request, console: &mut Console) -> End {
    let known = match block_on(app.libraries()) {
        Ok(known) => known,
        Err(error) => {
            console.problem(&error_text(&error));
            return End::Failed;
        }
    };
    if known.is_empty() {
        console.problem(t("cli.no_libraries"));
        return End::Failed;
    }
    let libraries = match chosen(known, &request.libraries) {
        Ok(libraries) => libraries,
        Err(text) => {
            console.problem(&text);
            return End::Misused;
        }
    };
    let mut end = End::Fine;
    for library in &libraries {
        if app.is_stopped() {
            break;
        }
        let done = match request.work {
            Work::Scan => {
                app.start_scan(library.id);
                Ok(finish(app, library, console))
            }
            Work::Match => match_titles(app, library, request.write, console),
            Work::Rename => rename(app, library, request, console),
        };
        end = end.max(done.unwrap_or_else(|error| {
            console.problem(&format!("{}: {}", library.name, error_text(&error)));
            End::Failed
        }));
    }
    if app.is_stopped() {
        console.problem(t("cli.stopped"));
        return End::Stopped;
    }
    if request.write {
        // The window does this after a while of quiet.
        let _ = block_on(app.refresh_servers_now());
        end = end.max(problems(app, console));
    }
    if !request.write && request.work != Work::Scan {
        console.problem(t("cli.only_preview"));
    }
    end
}

/// The libraries with these names, or all.
fn chosen(known: Vec<Library>, names: &[String]) -> std::result::Result<Vec<Library>, String> {
    if names.is_empty() {
        return Ok(known);
    }
    let mut chosen: Vec<Library> = Vec::new();
    for name in names {
        let wanted = name.trim().to_lowercase();
        let mut found = known.iter().filter(|library| library.name.trim().to_lowercase() == wanted);
        let library = found.next().ok_or_else(|| tr("cli.unknown_library", &[("name", name)]))?;
        if found.next().is_some() {
            return Err(tr("cli.unclear_library", &[("name", name)]));
        }
        if chosen.iter().all(|other| other.id != library.id) {
            chosen.push(library.clone());
        }
    }
    Ok(chosen)
}

/// Titles without a match, as nobody is there to decide about the others.
fn match_titles(app: &App, library: &Library, write: bool, console: &mut Console) -> Result<End> {
    let is_open = |attention: &[AttentionFlag]| {
        attention.iter().any(|flag| matches!(flag, AttentionFlag::Unidentified | AttentionFlag::NeedsReview))
    };
    let items = titles(app, library, is_open)?;
    let preview = WritePreview::default();
    if !items.is_empty() {
        let files = if write { Files::Write } else { Files::Preview(preview.clone()) };
        app.start_scrape(library.id, items, ScrapeOptions::default(), files);
    }
    let end = finish(app, library, console);
    for change in preview.changes() {
        let (name, path) = (kind_name(&change.kind).1, change.path.display());
        match &change.kind {
            FileChangeKind::Moved(from) => console.say(&[&name, &from.display(), &path]),
            _ => console.say(&[&name, &path]),
        }
    }
    Ok(end)
}

fn rename(app: &App, library: &Library, request: &Request, console: &mut Console) -> Result<End> {
    // The window asks what to do with it.
    if request.write && !block_on(app.interrupted_renames())?.is_empty() {
        console.problem(t("cli.interrupted"));
        return Ok(End::Failed);
    }
    let items = titles(app, library, |_| true)?;
    let mut plan = block_on(app.preview_rename(library.id, items.clone()))?;
    let unwanted = plan.items.iter().flat_map(|item| &item.operations);
    let unwanted = unwanted.filter(|operation| matches!(operation, RenameOperation::Trash { .. })).count();
    if unwanted > 0 && !request.trash {
        plan = block_on(app.preview_rename_without_trash(library.id, items))?;
        console.problem(&tr("cli.unwanted_stay", &[("name", &library.name), ("n", &number(unwanted))]));
    }
    let mut end = End::Fine;
    for conflict in plan.items.iter().flat_map(|item| &item.conflicts) {
        console.problem(&format!("{}: {}", conflict.path.display(), t(reason_key(conflict.reason))));
        end = End::Problems;
    }
    plan.items.retain(|item| item.conflicts.is_empty());
    show(&plan, console);
    if request.write && !plan.items.is_empty() {
        app.start_rename(library.id, plan);
    }
    Ok(end.max(finish(app, library, console)))
}

fn show(plan: &RenamePlan, console: &mut Console) {
    for item in &plan.items {
        // A file that makes room for another one goes by a name nobody needs to know.
        let mut hidden: HashMap<&Path, &PathBuf> = HashMap::new();
        for operation in &item.operations {
            match operation {
                RenameOperation::Move { from, to } => {
                    let from = hidden.remove(from.as_path()).unwrap_or(from);
                    if operation.is_detour() {
                        hidden.insert(to, from);
                    } else {
                        console.say(&[&t("confirm.moved"), &from.display(), &to.display()]);
                    }
                }
                RenameOperation::Trash { path, .. } => console.say(&[&t("confirm.trashed"), &path.display()]),
                RenameOperation::CreateFolder { .. } | RenameOperation::RemoveEmptyFolder { .. } => {}
            }
        }
    }
}

/// All but the hidden ones.
fn titles(app: &App, library: &Library, is_wanted: impl Fn(&[AttentionFlag]) -> bool) -> Result<Vec<ItemRef>> {
    Ok(match library.kind {
        LibraryKind::Movies => {
            let rows = block_on(app.movies(Some(library.id)))?.into_iter();
            rows.filter(|row| !row.hidden && is_wanted(&row.attention)).map(|row| ItemRef::Movie(row.id)).collect()
        }
        LibraryKind::Tv => {
            let rows = block_on(app.shows(Some(library.id)))?.into_iter();
            rows.filter(|row| !row.hidden && is_wanted(&row.attention)).map(|row| ItemRef::Show(row.id)).collect()
        }
    })
}

fn finish(app: &App, library: &Library, console: &mut Console) -> End {
    let end = problems(app, console);
    let key = match end {
        End::Fine => "cli.done",
        End::Problems => "cli.done_with_problems",
        _ => "cli.failed",
    };
    let count = match library.kind {
        LibraryKind::Movies => block_on(app.movies(Some(library.id))).map_or(0, |rows| rows.len()),
        LibraryKind::Tv => block_on(app.shows(Some(library.id))).map_or(0, |rows| rows.len()),
    };
    console.problem(&tr(key, &[("name", &library.name), ("n", &number(count))]));
    end
}

/// Waits for all jobs, also those that follow others, and tells what went wrong.
fn problems(app: &App, console: &mut Console) -> End {
    while app.jobs().iter().any(|job| matches!(job.progress.state, JobState::Queued | JobState::Running)) {
        thread::sleep(POLL);
    }
    let mut end = End::Fine;
    for job in app.jobs() {
        let id = job.progress.id;
        for line in app.job_output(id).lines() {
            console.problem(line);
        }
        let errors = app.job_errors(id);
        app.dismiss_job(id);
        // Without `ffprobe` only the details of videos are missing.
        if job.progress.kind == JobKind::Probe {
            continue;
        }
        if job.progress.state != JobState::Done {
            end = End::Failed;
        } else if !errors.is_empty() {
            end = end.max(End::Problems);
        }
        for error in errors {
            let place = if error.label.is_empty() { String::new() } else { format!("{}: ", error.label) };
            console.problem(&format!("{place}{}", code_text(error.code)));
        }
    }
    end
}
