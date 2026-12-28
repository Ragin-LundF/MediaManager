//! The page "Log": what it lists, how it is reached, and what goes to the clipboard.

use gpui_kit::{ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px};
use mm_app::{BulkChange, Files};
use mm_domain::ids::ItemRef;

use super::harness::{start, start_on, wait};
use super::movie::{click, go, movie_named, real_library, route, titles, wait_for_video_details};
use crate::app::actions::{ShowLog, ToggleActivity};
use crate::app::backend::{self, Backend, has_ended};
use crate::app::commands::{Command, dismiss_jobs, run};
use crate::app::library_data::LibraryData;
use crate::app::logbook::{Logbook, Mark};
use crate::app::route::Route;
use crate::ui::widgets::{toast, toast_problem};

fn copied(cx: &mut VisualTestContext) -> String {
    cx.read_from_clipboard().and_then(|item| item.text()).unwrap()
}

/// Every line without its time, latest entry first.
fn lines(only_problems: bool, cx: &mut VisualTestContext) -> Vec<String> {
    let text = cx.update(|_, cx| cx.global::<Logbook>().plain(only_problems));
    let line = |line: &str| if line.starts_with(' ') { line.to_owned() } else { line[10..].to_owned() };
    text.lines().map(line).collect()
}

#[gpui_kit::test]
fn menu_palette_and_activity_lead_to_the_log(cx: &mut TestAppContext) {
    let (workspace, cx) = start("lib/movies", cx);
    cx.dispatch_action(ShowLog);
    assert_eq!(route(&workspace, cx), Route::Log);
    cx.simulate_keystrokes("escape cmd-k");
    cx.simulate_input("show the log");
    cx.simulate_keystrokes("enter");
    assert_eq!(route(&workspace, cx), Route::Log);
    cx.simulate_keystrokes("escape");
    cx.dispatch_action(ToggleActivity);
    click("PushButton show-log", cx);
    assert_eq!(route(&workspace, cx), Route::Log);
    assert!(cx.debug_bounds("activity").is_none() && cx.debug_bounds("log").is_some());
}

#[gpui_kit::test]
fn all_problems_or_one_entry_are_copied(cx: &mut TestAppContext) {
    let (_, cx) = start("log", cx);
    click("PushButton copy-log", cx);
    let all = copied(cx);
    let kids =
        all.lines().position(|line| line.ends_with("Matching Kids series (Did not work, 12 of 86 titles, 3 problems)"));
    let kids = kids.unwrap_or_else(|| panic!("{all}"));
    assert!(all.lines().nth(kids + 1).unwrap().starts_with("    Problem: Pip and the Kite: "), "{all}");
    let moved = "    Moved: /Volumes/Archive/Movies/Night Ferry (1961)/Night Ferry (1961).mkv ← \
                 /Volumes/Archive/Movies/night.ferry.1961.mkv";
    assert!(all.lines().any(|line| line == moved), "{all}");

    click("log-filter-1", cx);
    click("PushButton copy-log", cx);
    let problems = copied(cx);
    assert_eq!(problems.lines().filter(|line| !line.starts_with(' ')).count(), 2, "{problems}");

    // The first entry is the oldest: the job with three problems.
    click("PushButton copy-entry-0", cx);
    assert!(copied(cx).contains("Kids series") && copied(cx).lines().count() == 4);
}

#[gpui_kit::test]
fn messages_jobs_and_files_stand_in_the_log_also_after_the_job_is_dismissed(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = real_library(temp.path(), &["Salt Road (1998)"], cx);
    let id = movie_named(library, "Salt Road", cx);
    let films = temp.path().join("Films/Salt Road (1998)");
    wait_for_video_details(cx);
    cx.dispatch_action(ShowLog);

    cx.update(|window, cx| toast("Before", window, cx));
    cx.update(|window, cx| run(Command::WriteNfo(library, vec![ItemRef::Movie(id)]), window, cx));
    let nfo = |cx: &mut gpui_kit::App| {
        let mut jobs = LibraryData::global(cx).jobs().iter();
        jobs.find(|job| job.progress.kind == mm_domain::jobs::JobKind::Nfo && has_ended(job)).map(|job| job.progress.id)
    };
    wait(cx, "the job ends", move |_, cx| nfo(cx).is_some());
    cx.update(|_, cx| dismiss_jobs(&[nfo(cx).unwrap()], cx));

    // Outside of a job.
    let app = cx.update(|_, cx| Backend::app(cx)).unwrap();
    let before = super::movie::stored(id, cx);
    let mut after = before.clone();
    after.metadata.plot = Some("Mine".to_owned());
    cx.foreground_executor.block_test(app.save_movie(before, after, Files::Write)).unwrap();
    cx.update(|window, cx| toast_problem("After", window, cx));

    let nfo = films.canonicalize().unwrap().join("Salt Road (1998).nfo").display().to_string();
    let expected = [
        "After (Problem)".to_owned(),
        format!("{nfo} (Replaced)"),
        "Writing NFO files for Films (Done, 1 title)".to_owned(),
        format!("    New: {nfo}"),
        "Before".to_owned(),
    ];
    let shown = lines(false, cx);
    assert_eq!(shown[..5], expected, "{shown:?}");
    let problems = lines(true, cx);
    assert!(problems[0] == "After (Problem)" && !problems.iter().any(|line| line.contains("NFO")), "{problems:?}");
    cx.run_until_parked();
    assert!(route(&workspace, cx) == Route::Log && cx.debug_bounds("log").is_some());

    // A job that changes nothing on the disk names no files.
    app.start_change(library, vec![ItemRef::Movie(id)], vec![BulkChange::Watched(true)], Files::AppOnly);
    wait(cx, "the change is logged", |_, cx| {
        let latest = cx.global::<Logbook>().entries(false).next().unwrap();
        latest.text.starts_with("Changing titles") && latest.details.is_empty() && latest.mark == Mark::Done
    });
}

#[gpui_kit::test]
fn what_is_read_stays_in_place_when_something_new_comes(cx: &mut TestAppContext) {
    let (_, cx) = start("log", cx);
    cx.update(|_, cx| (0..2100).for_each(|number| Logbook::note(format!("Message {number}"), false, cx)));
    cx.run_until_parked();
    let place = |id: u64, cx: &mut VisualTestContext| {
        cx.debug_bounds(format!("PushButton copy-entry-{id}").leak()).map(|bounds| bounds.origin.y)
    };
    let latest = cx.update(|_, cx| cx.global::<Logbook>().entries(false).next().unwrap().id);
    let first = place(latest, cx).expect("the latest is in sight");

    cx.update(|_, cx| Logbook::note("One more".to_owned(), true, cx));
    cx.run_until_parked();
    assert_eq!(place(latest + 1, cx), Some(first), "at the top the new one shows");

    cx.simulate_event(ScrollEvent {
        position: point(px(700.), px(500.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-3000.))),
        ..ScrollEvent::default()
    });
    cx.run_until_parked();
    let (read, before) = (0..latest).find_map(|id| Some((id, place(id, cx)?))).unwrap();
    cx.update(|_, cx| Logbook::note("Another one".to_owned(), true, cx));
    cx.run_until_parked();
    assert_eq!(place(read, cx), Some(before));
}

#[gpui_kit::test]
fn an_offline_window_has_a_log_too(cx: &mut TestAppContext, other: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("Offline");
    std::fs::create_dir(&folder).unwrap();
    let (_, library, normal) = real_library(temp.path(), &["Salt Road (1998)"], cx);
    let app = normal.update(|_, cx| Backend::app(cx)).unwrap();
    normal.foreground_executor.block_test(app.accept_offline_folder(folder.clone())).unwrap();

    other.executor().allow_parking();
    let opened = other.foreground_executor.block_test(backend::open_offline(folder)).unwrap();
    let (workspace, cx) = start_on(opened, other);
    wait(cx, "the movie is there", move |_, cx| titles(library, cx).len() == 1);
    go(&workspace, Route::Log, cx);
    assert!(cx.debug_bounds("empty").is_some());
    let edit = cx.update(|_, cx| Route::Edit(titles(library, cx)[0].item()));
    go(&workspace, edit, cx);
    assert_eq!(route(&workspace, cx), Route::Log);
    assert_eq!(lines(true, cx), ["This is an offline library, it can only be read (Problem)"]);
    assert!(cx.debug_bounds("log").is_some());
}
