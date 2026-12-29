//! Renames and their undo on a real disk, with failures and simulated crashes.
#![allow(clippy::unwrap_used, reason = "helpers of tests")]

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use mm_domain::ids::{ItemRef, MovieId, RenameOperationId, RootId};
use mm_domain::rename::{JournaledOperation, RenameOperation, missing_files};
use mm_files::{
    FileError, ItemOutcome, ItemState, JournalError, PathFailure, RenameObserver, execute_rename, settle_detours,
    undo_rename,
};
use tempfile::TempDir;

const ROOT: RootId = RootId(1);

/// A journal in memory. `trace` holds every call.
#[derive(Default)]
struct Journal {
    operations: Vec<JournaledOperation>,
    outcomes: Vec<ItemOutcome>,
    trace: Vec<(i64, &'static str)>,
    /// Refuses the write before this operation.
    fails_at: Option<i64>,
    /// Loses all marks after so many.
    marks_left: Option<usize>,
    /// Runs when the operation is about to run.
    sabotage: Option<(i64, Box<dyn Fn()>)>,
}

impl RenameObserver for Journal {
    fn before(&mut self, operation: RenameOperationId) -> Result<(), JournalError> {
        self.trace.push((operation.0, "before"));
        if let Some((at, action)) = &self.sabotage
            && *at == operation.0
        {
            action();
        }
        if self.fails_at == Some(operation.0) { Err("disk full".into()) } else { Ok(()) }
    }

    fn after(&mut self, operation: RenameOperationId, is_done: bool) -> Result<(), JournalError> {
        self.trace.push((operation.0, if is_done { "done" } else { "not done" }));
        if let Some(left) = &mut self.marks_left {
            if *left == 0 {
                return Ok(());
            }
            *left -= 1;
        }
        self.operations.iter_mut().find(|known| known.id == operation).unwrap().done = is_done;
        Ok(())
    }

    fn missing(&mut self, operation: RenameOperationId) -> Result<(), JournalError> {
        self.operations.iter_mut().find(|known| known.id == operation).unwrap().missing = true;
        Ok(())
    }

    fn item(&mut self, outcome: &ItemOutcome) {
        let failures = outcome
            .failures
            .iter()
            .map(|failure| PathFailure { path: failure.path.clone(), error: copy(&failure.error) });
        self.outcomes.push(ItemOutcome {
            item: outcome.item,
            root_id: outcome.root_id,
            state: outcome.state,
            failures: failures.collect(),
        });
    }
}

fn copy(error: &FileError) -> FileError {
    match error {
        FileError::InvalidPath => FileError::InvalidPath,
        FileError::OutsideRoot => FileError::OutsideRoot,
        FileError::NotFound => FileError::NotFound,
        FileError::TargetExists => FileError::TargetExists,
        FileError::DependsOnFailed => FileError::DependsOnFailed,
        FileError::Unclear => FileError::Unclear,
        FileError::Journal(_) => FileError::Journal("journal".into()),
        other => FileError::Trash(other.to_string()),
    }
}

struct Library {
    temp: TempDir,
    journal: Journal,
}

impl Library {
    /// Every file contains its own path, so mixed up files are noticed.
    fn new(files: &[&str], items: &[&[RenameOperation]]) -> Self {
        let temp = tempfile::tempdir().unwrap();
        for file in files {
            let path = temp.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, file).unwrap();
        }
        let mut operations = Vec::new();
        for (item, id) in items.iter().zip(1..) {
            for operation in *item {
                operations.push(JournaledOperation {
                    id: RenameOperationId(i64::try_from(operations.len()).unwrap() + 1),
                    item: ItemRef::Movie(MovieId(id)),
                    also: Vec::new(),
                    root_id: ROOT,
                    operation: operation.clone(),
                    done: false,
                    missing: false,
                });
            }
        }
        Self { temp, journal: Journal { operations, ..Journal::default() } }
    }

    fn path(&self, path: &str) -> PathBuf {
        self.temp.path().join(path)
    }

    fn roots(&self) -> HashMap<RootId, PathBuf> {
        HashMap::from([(ROOT, self.temp.path().to_owned())])
    }

    fn execute(&mut self) {
        let (operations, roots) = (self.journal.operations.clone(), self.roots());
        execute_rename(&operations, &roots, &mut self.journal, &AtomicBool::new(false));
    }

    fn undo(&mut self, was_interrupted: bool) {
        self.journal.outcomes.clear();
        let (operations, roots) = (self.journal.operations.clone(), self.roots());
        undo_rename(&operations, &roots, was_interrupted, &mut self.journal, &AtomicBool::new(false));
    }

    /// Paths as the disk spells them; folders end in `/`.
    fn files(&self) -> BTreeMap<String, String> {
        let mut found = BTreeMap::new();
        let mut folders = vec![String::new()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(self.temp.path().join(&folder)).unwrap() {
                let entry = entry.unwrap();
                let path = format!("{folder}{}", entry.file_name().to_str().unwrap());
                if path.contains("/._") || path.starts_with("._") {
                    continue; // macOS puts these beside files on volumes without extended attributes.
                }
                if entry.file_type().unwrap().is_dir() {
                    folders.push(format!("{path}/"));
                    found.insert(format!("{path}/"), String::new());
                } else {
                    let content = fs::read_to_string(entry.path()).unwrap();
                    found.insert(path, content);
                }
            }
        }
        found
    }

    fn states(&self) -> Vec<ItemState> {
        self.journal.outcomes.iter().map(|outcome| outcome.state).collect()
    }

    fn cause(&self, index: usize) -> &FileError {
        &self.journal.outcomes[index].failures[0].error
    }
}

fn mv(from: &str, to: &str) -> RenameOperation {
    RenameOperation::Move { from: from.into(), to: to.into() }
}

fn create(path: &str) -> RenameOperation {
    RenameOperation::CreateFolder { path: path.into() }
}

fn remove(path: &str) -> RenameOperation {
    RenameOperation::RemoveEmptyFolder { path: path.into() }
}

fn movie_to_folder() -> Vec<RenameOperation> {
    vec![
        create("Alien (1979)"),
        mv("dl/alien.mkv", "Alien (1979)/Alien.mkv"),
        mv("dl/alien.srt", "Alien (1979)/Alien.srt"),
        remove("dl"),
    ]
}

fn swap() -> Vec<RenameOperation> {
    vec![mv("a.mkv", ".mm-rename-1"), mv("b.mkv", "a.mkv"), mv(".mm-rename-1", "b.mkv")]
}

#[test]
fn renames_an_item_and_takes_it_back() {
    let mut library = Library::new(&["dl/alien.mkv", "dl/alien.srt"], &[&movie_to_folder()]);
    let before = library.files();

    library.execute();

    assert_eq!(library.states(), [ItemState::Done]);
    let after: Vec<_> = library.files().into_iter().filter(|(path, _)| !path.ends_with('/')).collect();
    assert_eq!(
        after,
        [
            ("Alien (1979)/Alien.mkv".to_owned(), "dl/alien.mkv".to_owned()),
            ("Alien (1979)/Alien.srt".to_owned(), "dl/alien.srt".to_owned())
        ]
    );
    assert!(!library.path("dl").exists());
    let expected: Vec<_> = (1..=4).flat_map(|id| [(id, "before"), (id, "done")]).collect();
    assert_eq!(library.journal.trace, expected);

    library.undo(false);

    assert_eq!(library.states(), [ItemState::Done]);
    assert_eq!(library.files(), before);
    assert!(library.journal.operations.iter().all(|operation| !operation.done));
}

#[test]
fn a_failure_in_the_middle_restores_the_item_and_the_next_one_runs() {
    let mut library = Library::new(
        &["dl/alien.mkv", "dl/alien.srt", "other.mkv"],
        &[&movie_to_folder(), &[mv("other.mkv", "Other.2.mkv")]],
    );
    // Another program takes the name after the check.
    let intruder = library.path("Alien (1979)/Alien.srt");
    library.journal.sabotage = Some((3, Box::new(move || fs::write(&intruder, "foreign").unwrap())));

    library.execute();

    assert_eq!(library.states(), [ItemState::Unchanged, ItemState::Done]);
    assert!(matches!(library.cause(0), FileError::TargetExists));
    let files = library.files();
    assert_eq!(files["dl/alien.mkv"], "dl/alien.mkv");
    assert_eq!(files["dl/alien.srt"], "dl/alien.srt");
    assert_eq!(files["Alien (1979)/Alien.srt"], "foreign");
    assert_eq!(files["Other.2.mkv"], "other.mkv");
}

#[test]
fn an_operation_the_journal_cannot_record_does_not_run() {
    let mut library = Library::new(&["dl/alien.mkv", "dl/alien.srt"], &[&movie_to_folder()]);
    let before = library.files();
    library.journal.fails_at = Some(3);

    library.execute();

    assert!(matches!(library.cause(0), FileError::Journal(_)));
    assert_eq!(library.files(), before);
}

#[test]
fn the_check_refuses_whole_items_before_anything_moves() {
    let mut library = Library::new(
        &["a.mkv", "b.mkv", "c.mkv", "taken.mkv"],
        &[
            &[mv("a.mkv", "a2.mkv"), mv("missing.srt", "a2.srt")],
            &[mv("b.mkv", "b2.mkv"), mv("b2.mkv", "taken.mkv")],
            &[mv("c.mkv", "../c.mkv")],
            &[mv("c.mkv", "nowhere/c.mkv")],
        ],
    );
    let before = library.files();

    library.execute();

    assert_eq!(library.states(), [ItemState::Unchanged; 4]);
    assert!(matches!(library.cause(0), FileError::NotFound));
    assert!(matches!(library.cause(1), FileError::TargetExists));
    assert!(matches!(library.cause(2), FileError::InvalidPath));
    assert!(matches!(library.cause(3), FileError::NotFound | FileError::DependsOnFailed));
    assert_eq!(library.journal.trace, []);
    assert_eq!(library.files(), before);
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_root_is_no_target() {
    let outside = tempfile::tempdir().unwrap();
    let mut library = Library::new(&["a.mkv"], &[&[create("out"), mv("a.mkv", "out/a.mkv")]]);
    std::os::unix::fs::symlink(outside.path(), library.path("out")).unwrap();

    library.execute();

    assert!(matches!(library.cause(0), FileError::OutsideRoot));
    assert!(library.path("a.mkv").exists());
}

#[test]
fn an_item_that_counts_on_a_failed_one_does_not_run() {
    // Without the first item "x.mkv" is still the old file, which must not become "z.mkv".
    let mut library = Library::new(
        &["x.mkv", "w.mkv", "v.mkv"],
        &[&[mv("x.mkv", "y.mkv"), mv("w.mkv", "x.mkv")], &[mv("x.mkv", "z.mkv")], &[mv("v.mkv", "u.mkv")]],
    );
    let before = library.files();
    library.journal.fails_at = Some(2);

    library.execute();

    assert_eq!(library.states(), [ItemState::Unchanged, ItemState::Unchanged, ItemState::Done]);
    assert!(matches!(library.cause(1), FileError::DependsOnFailed));
    library.undo(false);
    assert_eq!(library.files(), before);
}

#[test]
fn changes_of_case_and_unicode_form_only() {
    let (composed, decomposed) = ("Am\u{e9}lie", "Ame\u{301}lie");
    let mut library = Library::new(
        &["alien/alien.mkv", "alien/alien.nfo", &format!("{decomposed}.mkv")],
        &[
            &[mv("alien", "Alien"), mv("Alien/alien.mkv", "Alien/ALIEN.mkv")],
            &[mv(&format!("{decomposed}.mkv"), &format!("{composed}.mkv"))],
        ],
    );
    let before = library.files();

    library.execute();

    assert_eq!(library.states(), [ItemState::Done, ItemState::Done]);
    let files = library.files();
    assert_eq!(files["Alien/ALIEN.mkv"], "alien/alien.mkv");
    assert_eq!(files["Alien/alien.nfo"], "alien/alien.nfo");
    assert_eq!(files.len(), 4);

    library.undo(false);

    assert_eq!(library.files(), before);
}

#[test]
fn a_folder_with_unknown_files_stays() {
    let mut library = Library::new(&["dl/alien.mkv", "dl/alien.srt", "dl/notes.txt"], &[&movie_to_folder()]);
    let before = library.files();

    library.execute();

    assert_eq!(library.states(), [ItemState::Done]);
    assert!(library.path("dl/notes.txt").exists());
    library.undo(false);
    assert_eq!(library.files(), before);
}

#[test]
fn a_folder_that_was_there_before_survives_the_undo() {
    let mut library = Library::new(&["dl/alien.mkv", "dl/alien.srt"], &[&movie_to_folder()]);
    fs::create_dir(library.path("Alien (1979)")).unwrap();

    library.execute();
    library.undo(false);

    assert!(library.path("Alien (1979)").is_dir());
}

#[test]
fn undo_reports_what_it_cannot_restore_and_never_overwrites() {
    let mut library = Library::new(&["dl/alien.mkv", "dl/alien.srt"], &[&movie_to_folder()]);
    library.execute();
    fs::remove_file(library.path("Alien (1979)/Alien.srt")).unwrap();
    fs::create_dir(library.path("dl")).unwrap();
    fs::write(library.path("dl/alien.mkv"), "new download").unwrap();

    library.undo(false);

    assert_eq!(library.states(), [ItemState::Partial]);
    let failures = &library.journal.outcomes[0].failures;
    assert!(matches!(&failures[..], [PathFailure { error: FileError::TargetExists, .. }]), "{failures:?}");
    let missing = missing_files(&library.journal.operations).concat();
    assert_eq!(missing, ["dl/alien.srt", "Alien (1979)/Alien.srt"].map(Path::new));
    assert_eq!(library.files()["dl/alien.mkv"], "new download");
    assert_eq!(library.files()["Alien (1979)/Alien.mkv"], "dl/alien.mkv");
}

#[test]
fn an_offline_library_changes_nothing() {
    let mut library = Library::new(&["a.mkv"], &[&[mv("a.mkv", "b.mkv")]]);
    let operations = library.journal.operations.clone();
    let roots = HashMap::from([(ROOT, library.path("offline"))]);

    execute_rename(&operations, &roots, &mut library.journal, &AtomicBool::new(false));

    assert!(matches!(library.cause(0), FileError::NotFound));
    assert!(library.path("a.mkv").exists());
}

#[test]
fn cancel_stops_between_items() {
    let mut library = Library::new(&["a.mkv", "b.mkv"], &[&[mv("a.mkv", "a2.mkv")], &[mv("b.mkv", "b2.mkv")]]);
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let trigger = cancel.clone();
    library.journal.sabotage = Some((1, Box::new(move || trigger.store(true, Ordering::Relaxed))));
    let (operations, roots) = (library.journal.operations.clone(), library.roots());

    execute_rename(&operations, &roots, &mut library.journal, &cancel);

    assert_eq!(library.states(), [ItemState::Done]);
    assert!(library.path("b.mkv").exists());
}

struct Crash {
    files: &'static [&'static str],
    items: Vec<Vec<RenameOperation>>,
}

fn crashes() -> Vec<Crash> {
    vec![
        Crash {
            files: &["dl/alien.mkv", "dl/alien.srt", "Show/s1/e1.mkv"],
            items: vec![
                movie_to_folder(),
                vec![mv("Show", "The Show")],
                vec![
                    create("The Show/Season 1"),
                    mv("The Show/s1/e1.mkv", "The Show/Season 1/E1.mkv"),
                    remove("The Show/s1"),
                ],
                vec![mv("The Show", "the show")],
            ],
        },
        // The second takes the name of the first.
        Crash { files: &["x.mkv", "w.mkv"], items: vec![vec![mv("x.mkv", "y.mkv")], vec![mv("w.mkv", "x.mkv")]] },
        Crash { files: &["a.mkv", "b.mkv"], items: vec![swap()] },
        // An album gets into a folder with its own old name.
        Crash {
            files: &["Bears/1.mp3"],
            items: vec![vec![mv("Bears", ".mm-rename-1"), create("Bears"), mv(".mm-rename-1", "Bears/Bears (2001)")]],
        },
    ]
}

/// Does the first `count` operations the way an execution that is cut off does.
fn run_partly(library: &mut Library, count: usize, marks: usize) {
    for index in 0..count {
        let operation = library.journal.operations[index].operation.clone();
        match &operation {
            RenameOperation::CreateFolder { path } => fs::create_dir(library.temp.path().join(path)).unwrap(),
            RenameOperation::Move { from, to } => {
                fs::rename(library.temp.path().join(from), library.temp.path().join(to)).unwrap();
            }
            RenameOperation::RemoveEmptyFolder { path } => fs::remove_dir(library.temp.path().join(path)).unwrap(),
            RenameOperation::Trash { path, .. } => fs::remove_file(library.temp.path().join(path)).unwrap(),
        }
        library.journal.operations[index].done = index < marks;
    }
}

#[test]
fn undo_after_a_crash_at_any_point_and_with_any_marks_lost() {
    let only_files = |library: &Library| -> Vec<(String, String)> {
        library.files().into_iter().filter(|(path, _)| !path.ends_with('/')).collect()
    };
    for Crash { files, items } in crashes() {
        let items: Vec<&[RenameOperation]> = items.iter().map(Vec::as_slice).collect();
        let total: usize = items.iter().map(|item| item.len()).sum();
        for count in 0..=total {
            for marks in 0..=count {
                let mut library = Library::new(files, &items);
                let before = only_files(&library);
                run_partly(&mut library, count, marks);
                let crashed = only_files(&library);

                library.undo(true);

                let context = format!("{files:?}: {count} done, {marks} marks");
                if library.journal.outcomes.iter().any(|outcome| !outcome.failures.is_empty()) {
                    // Only a finished circle without any marks: it looks like one that never ran.
                    assert!(
                        matches!(library.cause(0), FileError::Unclear),
                        "{context}: {:?}",
                        library.journal.outcomes
                    );
                    assert!(files.contains(&"a.mkv") && marks == 0 && [0, total].contains(&count), "{context}");
                    assert_eq!(only_files(&library), crashed, "{context}");
                } else {
                    assert_eq!(only_files(&library), before, "{context}");
                }
            }
        }
    }
}

#[test]
fn an_undo_that_was_cut_off_can_be_repeated() {
    for Crash { files, items } in crashes() {
        let items: Vec<&[RenameOperation]> = items.iter().map(Vec::as_slice).collect();
        let total: usize = items.iter().map(|item| item.len()).sum();
        // The disk is in the state after `count` operations, the marks are as before the undo.
        for count in 1..=total {
            let mut library = Library::new(files, &items);
            let before = library.files();
            run_partly(&mut library, count, count);
            library.journal.operations.iter_mut().for_each(|operation| operation.done = true);

            library.undo(false);

            assert!(library.journal.outcomes.iter().all(|outcome| outcome.failures.is_empty()), "{files:?}: {count}");
            assert_eq!(library.files(), before, "{files:?}: {count}");
        }
    }
}

#[test]
fn a_file_that_only_looks_renamed_is_left_alone() {
    // The user renamed it himself, so the item was refused.
    let mut library = Library::new(&["b.mkv", "c.mkv"], &[&[mv("a.mkv", "b.mkv")], &[mv("c.mkv", "d.mkv")]]);
    library.execute();
    assert_eq!(library.states(), [ItemState::Unchanged, ItemState::Done]);

    library.undo(true);

    assert!(library.path("b.mkv").exists());
    assert!(Path::new(&library.path("c.mkv")).exists());
}

/// Leaves the run at that, and gives the files as the library knows them from the marks.
fn keep(library: &mut Library, known: &BTreeMap<String, String>) -> Result<BTreeMap<String, String>, FileError> {
    let mut rows = known.clone();
    let mut follow = |operation: &RenameOperation, is_done: bool| {
        let RenameOperation::Move { from, to } = operation else { return };
        let (from, to) = if is_done { (from, to) } else { (to, from) };
        let (from, to) = (from.to_str().unwrap(), to.to_str().unwrap());
        let is_at = |path: &str, place: &str| path == place || path.starts_with(&format!("{place}/"));
        rows.retain(|path, _| !is_at(path, to) || is_at(path, from));
        let rename = |path: String| if is_at(&path, from) { format!("{to}{}", &path[from.len()..]) } else { path };
        rows = std::mem::take(&mut rows).into_iter().map(|(path, content)| (rename(path), content)).collect();
    };
    library.journal.operations.iter().filter(|known| known.done).for_each(|known| follow(&known.operation, true));
    let (operations, roots) = (library.journal.operations.clone(), library.roots());
    let journal = &mut library.journal.operations;
    settle_detours(&operations, &roots, &mut |id, is_done| {
        let operation = journal.iter_mut().find(|known| known.id == id).unwrap();
        if operation.done != is_done {
            follow(&operation.operation, is_done);
        }
        operation.done = is_done;
        Ok(())
    })?;
    Ok(rows)
}

fn only_files(library: &Library) -> BTreeMap<String, String> {
    library.files().into_iter().filter(|(path, _)| !path.ends_with('/')).collect()
}

#[test]
fn a_kept_run_hides_no_file_and_the_library_loses_none() {
    let mut plans = crashes();
    plans.push(Crash {
        files: &["1.mkv", "2.mkv", "a.mkv", "b.mkv"],
        items: vec![vec![mv("2.mkv", "3.mkv"), mv("1.mkv", "2.mkv")], swap()],
    });
    plans.push(Crash {
        files: &["1.mkv", "2.mkv", "a.mkv", "b.mkv"],
        items: vec![vec![mv("2.mkv", "3.mkv")], vec![mv("1.mkv", "2.mkv")], swap()],
    });
    plans.push(Crash {
        files: &["a.mkv", "b.mkv"],
        items: vec![vec![
            mv("a.mkv", ".mm-rename-1"),
            mv("b.mkv", "a.mkv"),
            create("New"),
            mv(".mm-rename-1", "New/b.mkv"),
        ]],
    });
    for Crash { files, items } in plans {
        let items: Vec<&[RenameOperation]> = items.iter().map(Vec::as_slice).collect();
        let total: usize = items.iter().map(|item| item.len()).sum();
        for count in 0..=total {
            for marks in 0..=count {
                let mut library = Library::new(files, &items);
                let before = only_files(&library);
                run_partly(&mut library, count, marks);
                let context = format!("{files:?}: {count} done, {marks} marks");

                let rows = keep(&mut library, &before).unwrap_or_else(|error| panic!("{context}: {error}"));

                let kept = only_files(&library);
                assert!(!kept.keys().any(|path| path.contains(".mm-rename-")), "{context}: {kept:?}");
                // A finished circle at the end without any marks looks like one that never ran.
                let is_circle = items[items.len() - 1].len() == 3 && files.contains(&"a.mkv") && count == total;
                if is_circle && marks <= total - 3 {
                    assert_eq!(rows.len(), before.len(), "{context}");
                } else {
                    // A lost change of case alone does not show either; the next scan sees it.
                    let folded = |files: BTreeMap<String, String>| -> BTreeMap<String, String> {
                        files.into_iter().map(|(path, content)| (path.to_lowercase(), content)).collect()
                    };
                    assert_eq!(folded(rows), folded(kept), "{context}");
                }
            }
        }
    }
}

#[test]
fn a_hidden_file_whose_new_folder_was_never_made_goes_back() {
    let steps = [mv("a.mkv", ".mm-rename-1"), create("a.mkv"), mv(".mm-rename-1", "a.mkv/a.mkv")];
    let mut library = Library::new(&["a.mkv"], &[&steps]);
    let before = library.files();
    run_partly(&mut library, 1, 1);
    keep(&mut library, &before).unwrap();
    assert_eq!(library.files(), before);
    assert!(library.journal.operations.iter().all(|operation| !operation.done));
}

#[test]
fn a_file_that_may_be_hidden_on_an_offline_drive_is_not_given_up() {
    for (count, marks) in [(1, 1), (1, 0), (2, 1)] {
        let mut library = Library::new(&["a.mkv", "b.mkv"], &[&swap()]);
        run_partly(&mut library, count, marks);
        let offline = HashMap::from([(ROOT, library.path("offline"))]);
        let result = settle_detours(&library.journal.operations, &offline, &mut |_, _| Ok(()));
        assert!(matches!(result, Err(FileError::NotFound)), "{count} done, {marks} marks: {result:?}");
    }
    let mut library = Library::new(&["a.mkv", "b.mkv"], &[&swap()]);
    run_partly(&mut library, 3, 3);
    let offline = HashMap::from([(ROOT, library.path("offline"))]);
    settle_detours(&library.journal.operations, &offline, &mut |_, _| Ok(())).unwrap();
}

#[test]
fn a_file_that_is_at_none_of_its_names_is_named_and_the_rest_goes_on() {
    // The hidden one is gone, with and without its mark; then the renamed one after a run that ended well.
    for (count, marks) in [(1, 0), (1, 1), (3, 3)] {
        let mut library = Library::new(&["a.mkv", "b.mkv", "c.mkv"], &[&swap(), &[mv("c.mkv", "d.mkv")]]);
        run_partly(&mut library, count, marks);
        let gone = if count == 1 { ".mm-rename-1" } else { "b.mkv" };
        fs::remove_file(library.path(gone)).unwrap();
        if count == 1 {
            let roots = library.roots();
            let missing = settle_detours(&library.journal.operations, &roots, &mut |_, _| Ok(())).unwrap();
            assert_eq!(missing, [RenameOperationId(1)], "{marks} marks");
        } else {
            fs::rename(library.path("c.mkv"), library.path("d.mkv")).unwrap();
            library.journal.operations[3].done = true;
        }

        library.undo(count == 1);

        assert!(library.journal.outcomes.iter().all(|outcome| outcome.failures.is_empty()), "{marks} marks");
        let names: Vec<_> = missing_files(&library.journal.operations).concat();
        assert_eq!(names, ["a.mkv", "b.mkv", ".mm-rename-1"].map(Path::new), "{marks} marks");
        let left = BTreeMap::from(["b.mkv", "c.mkv"].map(|name| (name.to_owned(), name.to_owned())));
        assert_eq!(library.files(), left, "{marks} marks");
    }
}

#[test]
fn an_undo_after_keep_leaves_no_new_folder() {
    let plain = vec![create("New"), create("New/Sub"), mv("a.mkv", "New/Sub/a.mkv")];
    let detour = vec![mv("a.mkv", ".mm-rename-1"), create("New"), mv(".mm-rename-1", "New/a.mkv")];
    for (steps, counts) in [(plain, 3..=3), (detour, 1..=3)] {
        for count in counts {
            for marks in 0..=count {
                let mut library = Library::new(&["a.mkv"], &[&steps]);
                let before = library.files();
                run_partly(&mut library, count, marks);
                keep(&mut library, &before).unwrap();
                library.undo(true);
                assert_eq!(library.files(), before, "{steps:?}: {count} done, {marks} marks");
            }
        }
    }
}
