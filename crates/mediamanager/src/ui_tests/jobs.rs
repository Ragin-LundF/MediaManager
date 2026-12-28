//! What the activity offers after a job had problems.

use std::fs;

use gpui_kit::{Modifiers, TestAppContext, point, px};
use mm_domain::ids::ItemRef;

use super::harness::wait;
use super::movie::{click, go, movie_named, wait_for, wait_for_video_details};
use super::providers::matching_library;
use crate::app::actions::ToggleActivity;
use crate::app::backend::has_ended;
use crate::app::commands::{Command, run};
use crate::app::library_data::LibraryData;
use crate::app::route::Route;

#[gpui_kit::test]
fn a_damaged_nfo_is_replaced_after_a_question(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, _, cx) = matching_library(temp.path(), &["Salt Road (1998)"], cx);
    let nfo = temp.path().join("Films/Salt Road (1998)/Salt Road (1998).nfo");
    let damaged = "<movie><title>Salt Road</title><plot>half a sen";
    fs::write(&nfo, damaged).unwrap();
    let id = movie_named(library, "Salt Road", cx);
    wait_for_video_details(cx);
    cx.update(|window, cx| run(Command::WriteNfo(library, vec![ItemRef::Movie(id)]), window, cx));
    let nfo_job = |cx: &mut gpui_kit::App| {
        let jobs = LibraryData::global(cx).jobs();
        let job = jobs.iter().find(|job| job.progress.kind == mm_domain::jobs::JobKind::Nfo && has_ended(job));
        job.map(|job| job.progress.id.0)
    };
    wait(cx, "the job ends", move |_, cx| nfo_job(cx).is_some());
    go(&workspace, Route::library(library), cx);
    cx.dispatch_action(ToggleActivity);
    let button = format!("PushButton replace-{}", cx.update(|_, cx| nfo_job(cx)).unwrap()).leak();
    wait_for(button, cx);
    click(button, cx);
    wait_for("dialog-0", cx);
    assert_eq!(fs::read_to_string(&nfo).unwrap(), damaged, "nothing happens before the answer");

    // Its buttons are at the lower right.
    let question = cx.debug_bounds("dialog-0").expect("the question");
    cx.simulate_click(question.bottom_right() - point(px(60.), px(35.)), Modifiers::default());
    wait(cx, "the file is replaced", |_, _| fs::read_to_string(&nfo).unwrap().ends_with("</movie>\n"));
}
