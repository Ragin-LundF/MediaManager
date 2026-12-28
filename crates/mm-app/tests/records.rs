//! What the app remembers of its jobs and of changed files, for the log on screen.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]

mod common;

use common::{Fixture, movies_in, wait};
use mm_app::{BulkChange, ChangedFile, EndedJob, FileChangeKind, Files, Record, Recorded, WritePreview};
use mm_domain::ids::{ItemRef, LibraryId, Timestamp};
use mm_domain::jobs::{ErrorCode, JobKind, JobState};
use mm_domain::rename::RenameOperation;

fn items(fixture: &Fixture, library: LibraryId) -> Vec<ItemRef> {
    fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect()
}

/// "New Heat/Heat.nfo", "Moved Heat < Up", relative to the folder `Movies`.
fn describe(fixture: &Fixture, file: &ChangedFile) -> String {
    let root = fixture.path("Movies");
    let place = |path: &std::path::Path| path.strip_prefix(&root).unwrap().display().to_string();
    match &file.kind {
        FileChangeKind::Moved(from) => format!("Moved {} < {}", place(&file.path), place(from)),
        kind => format!("{kind:?} {}", place(&file.path)),
    }
}

fn loose(fixture: &Fixture) -> Vec<String> {
    let records = fixture.app.take_records().into_iter().filter_map(|record| match record.what {
        Recorded::File(file) => Some(describe(fixture, &file)),
        Recorded::Job(_) => None,
    });
    records.collect()
}

/// The last job of this kind, and its files. Fails when a file belongs to no job.
fn job(fixture: &Fixture, kind: JobKind) -> (EndedJob, Vec<String>) {
    let jobs = fixture.app.take_records().into_iter().map(|record| match record.what {
        Recorded::Job(job) => job,
        Recorded::File(file) => panic!("{file:?} belongs to the job"),
    });
    let job = jobs.filter(|job| job.status.progress.kind == kind).collect::<Vec<_>>().pop().unwrap();
    let mut files: Vec<_> = job.files.list.iter().map(|file| describe(fixture, file)).collect();
    files.sort();
    (job, files)
}

#[test]
fn written_files_stand_under_their_job_and_previews_leave_no_trace() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video"), ("Up (2009)/Up.mkv", "other")]);
    let titles = items(&fixture, library);
    fixture.app.take_records();
    let watched = |on| vec![BulkChange::Watched(on)];

    let work = mm_app::ItemWork::Change(watched(true));
    let preview = WritePreview::default();
    wait(fixture.app.preview_work(library, titles.clone(), work, preview.clone())).unwrap();
    assert_eq!(preview.changes().len(), 2);
    assert_eq!(fixture.app.take_records(), []);

    fixture.finish(fixture.app.start_change(library, titles.clone(), watched(true), Files::AppOnly));
    assert_eq!(job(&fixture, JobKind::Change).1, Vec::<String>::new(), "only the library changed");

    let change = fixture.app.start_change(library, titles.clone(), watched(false), Files::Write);
    fixture.finish(change);
    fixture.app.dismiss_job(change);
    let (ended, files) = job(&fixture, JobKind::Change);
    assert_eq!((ended.status.library, ended.status.progress.done), (Some(library), 2));
    assert_eq!(files, ["New Heat (1995)/Heat.nfo", "New Up (2009)/Up.nfo"]);

    fixture.finish(fixture.app.start_change(library, titles, watched(true), Files::Write));
    let (_, files) = job(&fixture, JobKind::Change);
    assert_eq!(files, ["Replaced Heat (1995)/Heat.nfo", "Replaced Up (2009)/Up.nfo"]);
    assert_eq!(fixture.app.take_records(), [], "each is given once");
}

#[test]
fn a_saved_edit_is_recorded_without_a_job() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video")]);
    fixture.app.take_records();
    let before = fixture.movie(library, "Heat");
    let mut after = before.clone();
    after.metadata.plot = Some("Mine".to_owned());
    wait(fixture.app.save_movie(before, after, Files::Write)).unwrap();
    assert_eq!(loose(&fixture), ["New Heat (1995)/Heat.nfo"]);
}

#[test]
fn what_could_not_go_to_the_trash_is_a_problem_and_no_change() {
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video"), ("Up (2009)/Up.mkv", "other")]);
    let trash = |title: &str| {
        let items = vec![ItemRef::Movie(fixture.movie(library, title).id)];
        fixture.finish(fixture.app.start_trash(library, items, Files::Write));
        job(&fixture, JobKind::Trash)
    };
    fixture.app.take_records();
    assert_eq!(trash("Heat").1, ["Trashed Heat (1995)"]);
    fixture.world.fill_trash();
    let (ended, files) = trash("Up");
    assert_eq!(files, Vec::<String>::new());
    let errors: Vec<_> = ended.errors.iter().map(|error| (error.label.as_str(), error.code)).collect();
    assert_eq!(errors, [("Up", ErrorCode::TrashFailed)]);
}

#[test]
fn a_file_that_went_to_the_trash_for_nothing_is_recorded() {
    let nfo = "<movie><title>Heat</title><year>1995</year></movie>";
    let (fixture, library) = movies_in(&[("Heat (1995)/Heat.mkv", "video"), ("Heat (1995)/Heat.nfo", nfo)]);
    fixture.app.take_records();
    fixture.world.break_writes();
    let watched = vec![BulkChange::Watched(true)];
    fixture.finish(fixture.app.start_change(library, items(&fixture, library), watched, Files::Write));
    let (ended, files) = job(&fixture, JobKind::Change);
    assert_eq!((ended.errors.len(), files), (1, vec!["Trashed Heat (1995)/Heat.nfo".to_owned()]));
}

/// Two movies in the folders of each other.
fn swapped() -> (Fixture, LibraryId) {
    let nfo = |title, year| format!("<movie><title>{title}</title><year>{year}</year></movie>");
    let (up, ran) = (nfo("Up", 2009), nfo("Ran", 1985));
    movies_in(&[
        ("Ran (1985)/movie.nfo", &up),
        ("Up (2009)/movie.nfo", &ran),
        ("Ran (1985)/a.mkv", "a"),
        ("Up (2009)/b.mkv", "bb"),
    ])
}

const SWAP: [&str; 2] = ["Moved Ran (1985) < Up (2009)", "Moved Up (2009) < Ran (1985)"];

#[test]
fn a_rename_and_its_undo_tell_where_files_went_but_no_hidden_names() {
    let (fixture, library) = swapped();
    let plan = wait(fixture.app.preview_rename(library, items(&fixture, library))).unwrap();
    assert!(plan.items.iter().any(|item| item.operations.iter().any(RenameOperation::is_detour)));
    fixture.app.take_records();
    fixture.finish(fixture.app.start_rename(library, plan));
    let (ended, there) = job(&fixture, JobKind::Rename);
    assert_eq!((ended.status.progress.state, ended.errors), (JobState::Done, Vec::new()));
    assert!(SWAP.iter().all(|line| there.iter().any(|file| file == line)), "{there:?}");

    let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
    fixture.finish(fixture.app.undo_rename(run));
    let (_, back) = job(&fixture, JobKind::UndoRename);
    assert_eq!(back.len(), there.len(), "{there:?} {back:?}");
    assert!(there.iter().chain(&back).all(|file| !file.contains(".mm-rename-")), "{there:?} {back:?}");
}

#[test]
fn an_undo_does_not_claim_what_the_user_has_moved_back() {
    let (fixture, library) = movies_in(&[("heat.1995.mkv", "video"), ("up.2009.mkv", "other")]);
    let plan = wait(fixture.app.preview_rename(library, items(&fixture, library))).unwrap();
    fixture.app.take_records();
    fixture.finish(fixture.app.start_rename(library, plan));
    let (_, there) = job(&fixture, JobKind::Rename);
    let heat = there.iter().find_map(|line| line.strip_prefix("Moved ")?.strip_suffix(" < heat.1995.mkv")).unwrap();
    std::fs::rename(fixture.path("Movies").join(heat), fixture.path("Movies/heat.1995.mkv")).unwrap();

    let run = wait(fixture.app.rename_runs()).unwrap()[0].id;
    fixture.finish(fixture.app.undo_rename(run));
    let (_, back) = job(&fixture, JobKind::UndoRename);
    assert!(back.len() == 1 && back[0].starts_with("Moved up.2009.mkv < "), "{there:?} {back:?}");
}

#[test]
fn an_exported_list_and_a_backup_are_recorded() {
    let (fixture, _) = movies_in(&[]);
    fixture.app.take_records();
    for _ in 0..2 {
        wait(fixture.app.write_list(fixture.path("Movies/list.csv"), b"Heat".to_vec())).unwrap();
    }
    assert_eq!(loose(&fixture), ["New list.csv", "Replaced list.csv"]);
    wait(fixture.app.back_up(fixture.path("backup"))).unwrap();
    let records = fixture.app.take_records();
    assert!(
        matches!(&records[..], [Record { what: Recorded::File(file), .. }]
        if file.kind == FileChangeKind::New && file.path.ends_with("backup")),
        "{records:?}"
    );
}

#[test]
fn a_file_brought_back_from_a_hidden_name_is_recorded() {
    let (fixture, library) = swapped();
    let plan = wait(fixture.app.preview_rename(library, items(&fixture, library))).unwrap();
    let run = fixture.store().begin_rename(&plan, Timestamp(1)).unwrap();
    // As if the app had died on the way.
    for operation in fixture.store().rename_operations(run).unwrap() {
        let RenameOperation::Move { from, to } = &operation.operation else { continue };
        std::fs::rename(fixture.path("Movies").join(from), fixture.path("Movies").join(to)).unwrap();
        if operation.operation.is_detour() {
            break;
        }
    }
    let fixture = fixture.reopen();
    wait(fixture.app.keep_rename(run)).unwrap();
    assert_eq!(loose(&fixture), ["Moved Up (2009) < .mm-rename-1"]);
}
