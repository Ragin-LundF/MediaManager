//! Programs of the user, run on titles: started by hand, or by themselves after a match or a rename.
//!
//! Titles come from the internet and names from files of others. So there is no shell, each placeholder is an argument of
//! its own, none can become an option or code, and scripts find everything in variables of their environment.

mod arguments;
mod run;

use std::path::Path;
use std::sync::Arc;

use mm_domain::commands::UserCommand;
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, JobId, LibraryId};
use mm_domain::jobs::{ErrorCode, JobKind};
use mm_store::Store;

pub use arguments::{CommandProblem, check};
use arguments::{Facts, fill};
use run::{End, run};

use crate::App;
use crate::app::Core;
use crate::items::{Scope, Target, label_of, problem, targets, videos};
use crate::jobs::{JobContext, Stop};

/// What a command can follow by itself.
#[derive(Debug, Clone, Copy)]
pub(crate) enum After {
    Match,
    Rename,
}

impl App {
    /// Runs a program of the user once for each movie and show; parts of a show stand for the show. Does nothing for a
    /// command the user has not allowed as it is.
    pub fn start_command(&self, library: LibraryId, items: Vec<ItemRef>, command: UserCommand) -> JobId {
        start(&self.core, library, items, command)
    }

    /// What the commands of a job wrote so far; only the end of it when it is long.
    #[must_use]
    pub fn job_output(&self, job: JobId) -> String {
        self.core.jobs.output(job)
    }
}

/// Starts what the user wants to run by itself after a match or a rename of `items`.
pub(crate) fn follow(core: &Arc<Core>, library: LibraryId, items: &[ItemRef], after: After) -> mm_store::Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let is_wanted = |command: &UserCommand| {
        command.is_allowed
            && match after {
                After::Match => command.after_match,
                After::Rename => command.after_rename,
            }
    };
    for command in core.settings()?.commands.into_iter().filter(is_wanted) {
        start(core, library, items.to_vec(), command);
    }
    Ok(())
}

fn start(core: &Arc<Core>, library: LibraryId, items: Vec<ItemRef>, command: UserCommand) -> JobId {
    let shared = Arc::clone(core);
    core.jobs.start(JobKind::Command, Some(library), move |job| run_all(&shared, library, &items, &command, job))
}

fn run_all(
    core: &Core,
    library: LibraryId,
    items: &[ItemRef],
    command: &UserCommand,
    job: &JobContext,
) -> Result<(), Stop> {
    if !command.is_allowed || check(command).is_err() {
        return Err(Stop::failed(command.name.clone(), ErrorCode::PermissionDenied));
    }
    let scope = Scope::load(&core.store, library)?;
    let mut targets = targets(&core.store, items)?;
    // The commands are written for movies and series.
    targets.retain(|target| !target.is_music());
    job.set_progress(0, u32::try_from(targets.len()).ok(), String::new);
    for target in &targets {
        job.check()?;
        let item = target.item();
        let label = label_of(&core.store, item);
        let result = match facts(&core.store, &scope, target)? {
            Some(facts) => run_one(command, &facts, &label, job)?,
            None => Err(ErrorCode::NotFound),
        };
        if let Err(code) = result {
            job.report(problem(item, &label, code));
        }
        job.advance(|| label);
    }
    Ok(())
}

fn run_one(command: &UserCommand, facts: &Facts, label: &str, job: &JobContext) -> Result<Result<(), ErrorCode>, Stop> {
    let arguments = match fill(&command.arguments, facts) {
        Ok(arguments) => arguments,
        Err(code) => return Ok(Err(code)),
    };
    let limit = command.time_limit.duration();
    let (end, output) = match run(&command.program, &arguments, &facts.variables(), limit, job.cancel_flag()) {
        Ok(done) => done,
        Err(error) => {
            tracing::warn!(%error, "a command cannot be started");
            return Ok(Err(crate::error::io_code(&error)));
        }
    };
    job.add_output(&format!("{}: {label}\n{output}", command.name));
    match end {
        End::Exit(true) => Ok(Ok(())),
        End::Exit(false) => Ok(Err(ErrorCode::CommandFailed)),
        End::TimedOut => Ok(Err(ErrorCode::TimedOut)),
        End::Cancelled => Err(Stop::Cancelled),
    }
}

/// `None` when the title is gone, belongs to another library, or its folder cannot be reached.
fn facts(store: &Store, scope: &Scope, target: &Target) -> mm_store::Result<Option<Facts>> {
    let (library, root_id, folder, files, title, year) = match target {
        Target::Movie(id) => match store.movie(*id)? {
            Some(movie) => {
                let data = movie.metadata;
                (movie.library_id, movie.root_id, movie.folder, movie.files, data.title, data.year)
            }
            None => return Ok(None),
        },
        Target::Show(id, _) => match store.show(*id)? {
            Some(show) => {
                let data = show.metadata;
                (show.library_id, show.root_id, show.folder, show.files, data.title, data.year)
            }
            None => return Ok(None),
        },
        Target::Set(_) | Target::Album(_) | Target::Artist(_) => return Ok(None),
    };
    let root = scope.library.roots.iter().find(|root| root.id == root_id);
    let Some(root) = root.filter(|_| library == scope.library.id) else { return Ok(None) };
    let text = |path: &Path| path.to_str().map(str::to_owned);
    let place = |file: &MediaFile| {
        let root = scope.library.roots.iter().find(|root| root.id == file.root_id)?;
        text(&root.path.join(&file.path))
    };
    let folder = root.path.join(folder);
    if !folder.is_dir() {
        return Ok(None);
    }
    let path = if matches!(target, Target::Movie(_)) { videos(&files).next().and_then(place) } else { text(&folder) };
    let nfo = files.iter().find(|file| file.role == FileRole::Nfo && !file.missing).and_then(place);
    Ok(Some(Facts { path, folder: text(&folder), nfo, title, year: year.map(|year| year.to_string()) }))
}
