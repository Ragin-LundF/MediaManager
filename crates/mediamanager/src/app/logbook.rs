//! What happened while the app is open: messages, jobs that ended and files that changed. In memory only.

use std::collections::VecDeque;

use gpui_kit::{App, Global};
use mm_app::{ChangedFile, EndedJob, FileChangeKind, Record, Recorded};
use mm_domain::ids::Timestamp;
use mm_domain::jobs::{JobKind, JobState};
use time::OffsetDateTime;

use super::backend::Backend;
use super::i18n::{clock, number, t, tr};
use super::library_data::Job;
use crate::ui::confirm::kind_name;
use crate::ui::jobs::{cause_text, job_text, state_text};

/// Older entries go.
const MOST: usize = 2000;

#[derive(Default)]
pub struct Logbook {
    /// Oldest first, their ids without a gap.
    entries: VecDeque<Entry>,
    next: u64,
}

impl Global for Logbook {}

/// Its texts stay in the language that they came in.
pub struct Entry {
    pub id: u64,
    pub time: Timestamp,
    pub mark: Mark,
    pub text: String,
    /// How it ended, or what happened to the file. Empty for plain messages.
    pub state: String,
    pub details: Vec<Detail>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Message,
    Done,
    Stopped,
    Problem,
}

pub enum Detail {
    Problem(String),
    /// Good to know, but nothing went wrong.
    Hint(String),
    /// So many problems that are not listed.
    MoreProblems(usize),
    File(ChangedFile),
    /// So many files that are not listed.
    More(usize),
}

impl Logbook {
    /// A message that was shown to the user.
    pub fn note(text: String, is_problem: bool, cx: &mut App) {
        // What led to the message comes first.
        Self::collect(cx);
        let (mark, state) =
            if is_problem { (Mark::Problem, t("logbook.problem").to_owned()) } else { (Mark::Message, String::new()) };
        let time = Timestamp(OffsetDateTime::now_utc().unix_timestamp());
        cx.default_global::<Self>().add(Entry { id: 0, time, mark, text, state, details: Vec::new() });
    }

    /// Takes over what the app has done since the last time.
    pub fn collect(cx: &mut App) {
        let records = Backend::app(cx).map_or_default(|app| app.take_records());
        Self::add_records(records, cx);
    }

    pub fn add_records(records: Vec<Record>, cx: &mut App) {
        let entries: Vec<Entry> = records.into_iter().map(|record| entry(record, cx)).collect();
        if entries.is_empty() {
            return;
        }
        let logbook = cx.default_global::<Self>();
        for entry in entries {
            logbook.add(entry);
        }
    }

    fn add(&mut self, entry: Entry) {
        self.entries.push_back(Entry { id: self.next, ..entry });
        self.next += 1;
        if self.entries.len() > MOST {
            self.entries.pop_front();
        }
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        let place = id.checked_sub(self.entries.front()?.id)?;
        self.entries.get(usize::try_from(place).ok()?)
    }

    /// Latest first.
    pub fn entries(&self, only_problems: bool) -> impl Iterator<Item = &Entry> {
        self.entries.iter().rev().filter(move |entry| !only_problems || entry.mark == Mark::Problem)
    }

    /// What is listed, for the clipboard.
    pub fn plain(&self, only_problems: bool) -> String {
        self.entries(only_problems).map(|entry| entry.plain(only_problems)).collect::<Vec<_>>().join("\n")
    }
}

impl Entry {
    /// With `only_problems` without the files that changed.
    pub fn details(&self, only_problems: bool) -> impl Iterator<Item = (usize, &Detail)> {
        let details = self.details.iter().enumerate();
        details
            .filter(move |(_, detail)| !only_problems || matches!(detail, Detail::Problem(_) | Detail::MoreProblems(_)))
    }

    pub fn plain(&self, only_problems: bool) -> String {
        let state = if self.state.is_empty() { String::new() } else { format!(" ({})", self.state) };
        let head = format!("{}  {}{state}", clock(self.time), self.text);
        let details = self.details(only_problems).map(|(_, detail)| match detail {
            Detail::Problem(problem) => format!("{}: {problem}", t("logbook.problem")),
            Detail::Hint(hint) => format!("{}: {hint}", t("logbook.hint")),
            Detail::File(file) => format!("{}: {}", kind_name(&file.kind).1, file_text(file)),
            Detail::More(count) => more_text(*count),
            Detail::MoreProblems(count) => more_problems_text(*count),
        });
        std::iter::once(head).chain(details).collect::<Vec<_>>().join("\n    ")
    }
}

/// The whole path, for a moved file also the old one.
pub fn file_text(file: &ChangedFile) -> String {
    match &file.kind {
        FileChangeKind::Moved(old) => format!("{} ← {}", file.path.display(), old.display()),
        _ => file.path.display().to_string(),
    }
}

pub fn more_text(count: usize) -> String {
    tr(if count == 1 { "logbook.more_one" } else { "logbook.more" }, &[("n", &number(count))])
}

pub fn more_problems_text(count: usize) -> String {
    tr(if count == 1 { "logbook.more_problems_one" } else { "logbook.more_problems" }, &[("n", &number(count))])
}

fn entry(Record { time, what }: Record, cx: &App) -> Entry {
    match what {
        Recorded::File(file) => Entry {
            id: 0,
            time,
            mark: Mark::Done,
            text: file_text(&file),
            state: kind_name(&file.kind).1.to_owned(),
            details: Vec::new(),
        },
        Recorded::Job(EndedJob { status, errors, files }) => {
            let listed = errors.iter().filter(|error| !error.code.is_hint()).count();
            let more_problems = (status.progress.error_count as usize).saturating_sub(listed);
            let more_problems = (more_problems > 0).then_some(Detail::MoreProblems(more_problems));
            let problems = errors.iter().map(|error| {
                let cause = cause_text(&status, error);
                let text = if error.label.is_empty() { cause.to_owned() } else { format!("{}: {cause}", error.label) };
                if error.code.is_hint() { Detail::Hint(text) } else { Detail::Problem(text) }
            });
            let more = (files.more > 0).then_some(Detail::More(files.more));
            let mark = match status.progress.state {
                JobState::Failed => Mark::Problem,
                _ if status.progress.error_count > 0 => Mark::Problem,
                JobState::Cancelled => Mark::Stopped,
                _ => Mark::Done,
            };
            Entry {
                id: 0,
                time,
                mark,
                text: job_text(&status, cx),
                state: end_text(&status),
                details: problems
                    .chain(more_problems)
                    .chain(files.list.into_iter().map(Detail::File))
                    .chain(more)
                    .collect(),
            }
        }
    }
}

/// "Done, 86 titles, 1 problem".
fn end_text(job: &Job) -> String {
    let progress = &job.progress;
    let mut parts = vec![state_text(job)];
    parts.extend(count_text(job));
    if progress.error_count > 0 {
        let key = if progress.error_count == 1 { "job.error_one" } else { "job.errors" };
        parts.push(tr(key, &[("n", &number(progress.error_count as usize))]));
    }
    parts.join(", ")
}

/// How much it got done, where that says something.
fn count_text(job: &Job) -> Option<String> {
    let progress = &job.progress;
    let (one, many, of) = match progress.kind {
        JobKind::Sync | JobKind::ServerRefresh | JobKind::Offline => return None,
        // Folders and files, not titles.
        JobKind::Trash if job.library.is_none() => return None,
        JobKind::Scan
        | JobKind::Probe
        | JobKind::Check
        | JobKind::Subtitles
        | JobKind::WriteTags
        | JobKind::RestoreTags => ("logbook.file", "logbook.files", "logbook.of_files"),
        _ => ("logbook.title_one", "logbook.titles", "logbook.of_titles"),
    };
    let done = progress.done as usize;
    match progress.total.map(|total| total as usize).filter(|total| *total != done) {
        Some(total) => Some(tr(of, &[("a", &number(done)), ("b", &number(total))])),
        None if done == 0 => None,
        None => Some(tr(if done == 1 { one } else { many }, &[("n", &number(done))])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_keeps_the_latest_entries_and_finds_them() {
        let mut logbook = Logbook::default();
        for number in 0..MOST + 3 {
            let (time, state, details) = (Timestamp(0), String::new(), Vec::new());
            logbook.add(Entry { id: 0, time, mark: Mark::Message, text: number.to_string(), state, details });
        }
        assert_eq!(logbook.entries(false).count(), MOST);
        assert_eq!(logbook.entries(false).next().unwrap().text, (MOST + 2).to_string());
        assert!(logbook.get(2).is_none() && logbook.get(MOST as u64 + 3).is_none());
        assert_eq!(logbook.get(3).unwrap().text, "3");
    }
}
