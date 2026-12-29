//! Trailers and subtitles: the dialogs to pick one, the question, the activity and the settings.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::{ErrorCode, JobKind};

use super::harness::{ask_before_writing, start, wait};
use super::movie::{click, movie_named, wait_for};
use super::providers::{World, matching_library};
use super::settings::{click_end, open, show};
use super::test_server::{Reply, TestServer};
use crate::app::backend::{Backend, has_ended};
use crate::app::commands::{Command, obstacle, run};
use crate::app::demo::MOVIES;
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;
use crate::ui::extras::{pick_subtitle, pick_trailer};
use crate::ui::settings::Group;
use crate::ui::shell::Workspace;

const NAME: &str = "Salt Road (1998)";
const WRITE: &str = "PushButton confirm-write";
const FIRST: &str = "https://www.youtube.com/watch?v=aaaaaaaaaaa";
const SECOND: &str = "https://www.youtube.com/watch?v=bbbbbbbbbbb";

/// A movie with two trailers, in an app that asks before it writes.
fn movie<'a>(
    folder: &Path,
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, LibraryId, ItemRef, World, &'a mut VisualTestContext) {
    fs::create_dir_all(folder.join("Films").join(NAME)).unwrap();
    let nfo = format!("<movie><title>Salt Road</title><trailer>{FIRST}</trailer><trailer>{SECOND}</trailer></movie>");
    fs::write(folder.join("Films").join(NAME).join(format!("{NAME}.nfo")), nfo).unwrap();
    let (workspace, library, world, cx) = matching_library(folder, &[NAME], cx);
    let id = movie_named(library, "Salt Road", cx);
    // Never the one that is installed here.
    let ytdlp = folder.join("no-yt-dlp");
    change_settings(|settings| settings.trailers.ytdlp_path = Some(ytdlp), cx);
    ask_before_writing(true, cx);
    (workspace, library, ItemRef::Movie(id), world, cx)
}

/// Stored at once, not after a moment.
pub fn change_settings(change: impl FnOnce(&mut mm_domain::settings::Settings), cx: &mut VisualTestContext) {
    let saving = cx.update(|_, cx| {
        change(&mut cx.global_mut::<SettingsModel>().0);
        Backend::app(cx).unwrap().save_settings(cx.global::<SettingsModel>().0.clone())
    });
    cx.foreground_executor.block_test(saving).unwrap();
}

/// What the last job of this kind had problems with, once it ended.
fn errors(kind: JobKind, cx: &mut VisualTestContext) -> Vec<ErrorCode> {
    let ended = move |cx: &gpui_kit::App| {
        let jobs = LibraryData::global(cx).jobs();
        jobs.iter().find(|job| job.progress.kind == kind && has_ended(job)).map(|job| job.progress.id)
    };
    wait(cx, "the job ends", move |_, cx| ended(cx).is_some());
    cx.update(|_, cx| {
        let errors = Backend::app(cx).unwrap().job_errors(ended(cx).unwrap());
        errors.iter().map(|error| error.code).collect()
    })
}

#[gpui_kit::test]
fn a_trailer_is_picked_shown_and_loaded(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (_, library, item, _, cx) = movie(temp.path(), cx);
    let script = temp.path().join("yt-dlp");
    fs::write(&script, "#!/bin/sh\nfor link in \"$@\"; do :; done\nprintf '0000ftypmp42%s' \"$link\" > trailer.mp4\n")
        .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    change_settings(|settings| settings.trailers.ytdlp_path = Some(script), cx);

    cx.update(|window, cx| pick_trailer(library, item, NAME, window, cx));
    wait_for("trailer-1", cx);
    click("trailer-1", cx);
    click("PushButton take", cx);
    wait_for(WRITE, cx);
    let trailer = temp.path().join("Films").join(NAME).join(format!("{NAME}-trailer.mp4"));
    assert!(!trailer.exists(), "nothing happens before the answer");
    cx.simulate_keystrokes("enter");
    assert_eq!(errors(JobKind::Trailers, cx), []);
    assert_eq!(fs::read_to_string(trailer).unwrap(), format!("0000ftypmp42{SECOND}"));
}

#[gpui_kit::test]
fn a_missing_program_is_named(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (_, library, item, _, cx) = movie(temp.path(), cx);
    cx.update(|window, cx| run(Command::GetTrailers(library, vec![item]), window, cx));
    wait_for(WRITE, cx);
    assert!(cx.update(|_, cx| LibraryData::global(cx).jobs().iter().all(|job| job.progress.kind != JobKind::Trailers)));
    cx.simulate_keystrokes("enter");
    assert_eq!(errors(JobKind::Trailers, cx), [ErrorCode::YtDlpMissing]);
}

#[gpui_kit::test]
fn a_subtitle_is_picked_and_saved(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (_, library, item, world, cx) = movie(temp.path(), cx);
    let hit = |file: u32| {
        format!(r#"{{"attributes":{{"language":"en","release":"R{file}","files":[{{"file_id":{file}}}]}}}}"#)
    };
    let server = TestServer::start(vec![
        Reply::ok("/login", r#"{"token":"T"}"#),
        Reply::ok("/infos/user", r#"{"data":{"allowed_downloads":20,"remaining_downloads":12}}"#),
        Reply::ok("/subtitles", &format!(r#"{{"data":[{},{}]}}"#, hit(1), hit(2))),
        Reply::ok("/download", r#"{"link":"https://dl.test/a","remaining":11}"#),
    ]);
    *world.subtitles.lock().unwrap() = Some(server.url.clone());

    cx.update(|window, cx| pick_subtitle(library, item, NAME, window, cx));
    wait_for("subtitle-1", cx);
    click("subtitle-1", cx);
    click("PushButton take", cx);
    wait_for(WRITE, cx);
    let asked = |server: &TestServer| server.requests().iter().any(|request| request.contains(r#""file_id":2"#));
    assert!(!asked(&server), "a question costs no download");
    cx.simulate_keystrokes("enter");
    let subtitle = temp.path().join("Films").join(NAME).join(format!("{NAME}.en.srt"));
    wait(cx, "the subtitle is there", |_, _| subtitle.exists());
    assert!(asked(&server));
}

#[gpui_kit::test]
fn the_settings_of_trailers_and_subtitles(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (_, _, _, world, main) = movie(temp.path(), cx);
    let user = r#"{"data":{"allowed_downloads":20,"remaining_downloads":12}}"#;
    let server = TestServer::start(vec![Reply::ok("/login", r#"{"token":"T"}"#), Reply::ok("/infos/user", user)]);
    *world.subtitles.lock().unwrap() = Some(server.url.clone());
    let (view, cx) = open(main);
    // All of the page is on screen.
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1000.), gpui_kit::px(4000.)));
    show(&view, Group::Sources, cx);
    let settings = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.global::<SettingsModel>().0.clone());

    assert!(!settings(cx).trailers.after_match, "off until the user wants it");
    click_end("row settings.trailer_after_match", 18., cx);
    click("trailer-quality-0", cx);
    let trailers = settings(cx).trailers;
    assert_eq!((trailers.after_match, trailers.max_height), (true, 720));

    let row = cx.debug_bounds("row settings.subtitle_languages").unwrap();
    let add = gpui_kit::point(row.left() + gpui_kit::px(40.), row.bottom() - gpui_kit::px(27.));
    cx.simulate_click(add, gpui_kit::Modifiers::none());
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(settings(cx).subtitles.languages, ["de"]);
    click("PushButton remove German", cx);
    assert_eq!(settings(cx).subtitles.languages, [""; 0]);

    // The account has two fields, which are kept together.
    let stored = |world: &World| world.secrets.lock().unwrap().clone();
    click_end("row settings.subtitle_account", 40., cx);
    wait_for("subtitle-user", cx);
    cx.simulate_input("ada b");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("pass word");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(stored(&world), [], "a name with a space would be cut");
    click("subtitle-user", cx);
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("ada");
    cx.simulate_keystrokes("enter enter");
    let account = ("opensubtitles-login".to_owned(), "ada pass word".to_owned());
    wait(cx, "the account is kept", |_, _| stored(&world) == [account.clone()]);

    click("PushButton ask-quota", cx);
    wait(cx, "the server was asked", |_, _| server.targets().iter().any(|target| target.contains("/infos/user")));
}

#[gpui_kit::test]
fn the_demo_loads_nothing(cx: &mut TestAppContext) {
    let (_, cx) = start("lib/movies", cx);
    for command in [Command::GetTrailers(MOVIES, Vec::new()), Command::GetSubtitles(MOVIES, Vec::new())] {
        assert!(cx.update(|_, cx| obstacle(&command, MOVIES, cx)).is_some());
    }
}
