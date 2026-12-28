//! What the app did, for the log on screen: jobs that ended and files that changed. It waits here until somebody takes
//! it, so thousands of files make no more than one event.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mm_domain::ids::Timestamp;
use mm_domain::jobs::ItemError;

use crate::app::{Core, now};
use crate::jobs::JobContext;
use crate::{App, FileChangeKind, JobStatus};

/// Records that wait at most; older ones are lost. Not everybody takes them.
const WAITING: usize = 2000;
/// Problems of one job that are kept.
pub(crate) const ERRORS_PER_JOB: usize = 500;
/// Files of one job that are kept with their paths.
pub(crate) const FILES_PER_JOB: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub time: Timestamp,
    pub what: Recorded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    Job(EndedJob),
    /// Changed outside of jobs.
    File(ChangedFile),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedJob {
    pub status: JobStatus,
    /// The first ones; the status counts all.
    pub errors: Vec<ItemError>,
    pub files: ChangedFiles,
}

/// The first files that a job changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangedFiles {
    pub list: Vec<ChangedFile>,
    /// Those that are not in the list any more.
    pub more: usize,
}

/// A file or folder with its whole path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: PathBuf,
    pub kind: FileChangeKind,
}

impl App {
    /// Jobs that ended and files that changed since the last call, oldest first.
    pub fn take_records(&self) -> Vec<Record> {
        self.core.events.take_records()
    }
}

impl Core {
    /// The same app, whose changes to files belong to `job`.
    pub fn for_job(&self, job: &JobContext) -> Arc<Self> {
        let mut core = self.clone();
        core.job = Some(job.id());
        Arc::new(core)
    }

    /// To be called after a file or folder changed. All paths are relative to `root`.
    pub fn note_file(&self, root: &Path, path: &Path, kind: FileChangeKind) {
        let kind = match kind {
            FileChangeKind::Moved(from) => FileChangeKind::Moved(root.join(from)),
            kind => kind,
        };
        let file = ChangedFile { path: root.join(path), kind };
        let left = match self.job {
            Some(job) => self.jobs.add_file(job, file),
            None => Some(file),
        };
        if let Some(file) = left {
            self.events.record_file(file);
        }
    }
}

impl ChangedFiles {
    pub(crate) fn add(&mut self, file: ChangedFile) {
        if self.list.len() < FILES_PER_JOB {
            self.list.push(file);
        } else {
            self.more += 1;
        }
    }
}

/// Records that nobody has taken yet.
#[derive(Debug, Default)]
pub(crate) struct Records(VecDeque<Record>);

impl Records {
    /// Whether it is the first one.
    pub fn add(&mut self, what: Recorded) -> bool {
        if self.0.len() == WAITING {
            self.0.pop_front();
        }
        self.0.push_back(Record { time: now(), what });
        self.0.len() == 1
    }

    pub fn take(&mut self) -> Vec<Record> {
        std::mem::take(&mut self.0).into()
    }
}

/// The moves of one title, as one move per file: names on the way count as little as moves that were taken back.
#[derive(Debug, Default)]
pub(crate) struct Moves(Vec<(PathBuf, PathBuf)>);

impl Moves {
    pub fn add(&mut self, from: &Path, to: &Path) {
        if let Some(index) = self.0.iter().position(|(_, now)| now == from) {
            to.clone_into(&mut self.0[index].1);
            if self.0[index].0 == to {
                self.0.remove(index);
            }
        } else {
            self.0.push((from.to_owned(), to.to_owned()));
        }
    }

    /// From where to where.
    pub fn take(&mut self) -> Vec<(PathBuf, PathBuf)> {
        std::mem::take(&mut self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_keeps_its_first_files_and_counts_the_others() {
        let mut files = ChangedFiles::default();
        for number in 0..5000 {
            files.add(ChangedFile { path: number.to_string().into(), kind: FileChangeKind::New });
        }
        assert_eq!((files.list.len(), files.more), (FILES_PER_JOB, 5000 - FILES_PER_JOB));
        assert_eq!(files.list[0].path, Path::new("0"));
    }

    #[test]
    fn a_file_on_a_detour_moves_once_and_one_that_is_back_never() {
        let mut moves = Moves::default();
        for (from, to) in [("a", "hidden"), ("b", "a"), ("hidden", "b"), ("c", "d"), ("d", "c")] {
            moves.add(Path::new(from), Path::new(to));
        }
        let moves: Vec<_> = moves.take().into_iter().map(|(from, to)| (from.display().to_string(), to)).collect();
        assert_eq!(moves, [("a".to_owned(), "b".into()), ("b".to_owned(), "a".into())]);
    }
}
