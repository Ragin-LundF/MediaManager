use std::fs;

use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};
use mm_domain::commands::UserCommand;
use mm_domain::ids::ItemRef;

use super::backup::{agree, settle};
use super::harness::{start, wait};
use super::movie::{go, movie_named, real_library};
use super::settings::{click, open, show, wait_for};
use crate::app::actions::ToggleActivity;
use crate::app::commands::{Command, run};
use crate::app::library_data::LibraryData;
use crate::app::route::Route;
use crate::app::settings_model::SettingsModel;
use crate::ui::settings::Group;

fn commands(cx: &mut VisualTestContext) -> Vec<UserCommand> {
    cx.update(|_, cx| cx.global::<SettingsModel>().0.commands.clone())
}

/// Clicks into the field at the bottom of a row and types.
fn fill(row: &'static str, text: &str, cx: &mut VisualTestContext) {
    let bounds = cx.debug_bounds(row).unwrap_or_else(|| panic!("no {row}"));
    let field = gpui_kit::point(bounds.center().x, bounds.bottom() - gpui_kit::px(24.));
    cx.simulate_click(field, Modifiers::none());
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input(text);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_command_has_to_be_allowed_again_after_a_change(cx: &mut TestAppContext) {
    let (_, main) = start("lib/movies", cx);
    let (view, cx) = open(main);
    show(&view, Group::Commands, cx);
    assert!(cx.debug_bounds("row settings.program").is_none(), "there is none yet");
    click("PushButton add-command", cx);
    assert!(cx.debug_bounds("problem").is_some(), "it has no program");
    fill("row settings.program", "/bin/echo", cx);
    fill("row settings.arguments", "{titel}", cx);
    assert!(cx.debug_bounds("problem").is_some(), "there is no such stand-in");
    fill("row settings.arguments", "{title}", cx);
    assert!(cx.debug_bounds("problem").is_some(), "titles are only in the environment");
    fill("row settings.arguments", "{path}", cx);
    assert!(cx.debug_bounds("problem").is_none());

    click("PushButton allow-command", cx);
    assert!(!commands(cx)[0].is_allowed, "asks first");
    agree(cx);
    settle(cx);
    let [command] = &commands(cx)[..] else { panic!("one command") };
    assert_eq!((command.program.to_str().unwrap(), &command.arguments[..]), ("/bin/echo", &["{path}".to_owned()][..]));
    assert!(command.is_allowed && !command.after_match && !command.after_rename);
    fill("row settings.arguments", "{year}", cx);
    assert!(!commands(cx)[0].is_allowed);
}

#[cfg(unix)]
#[gpui_kit::test]
fn a_new_command_asks_before_it_runs_and_shows_its_output(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (workspace, library, cx) = real_library(temp.path(), &["Salt Road (1998)"], cx);
    let mark = temp.path().join("mark");
    let command = UserCommand {
        name: "Mark".to_owned(),
        program: "/usr/bin/touch".into(),
        arguments: vec!["--".to_owned(), mark.display().to_string()],
        ..UserCommand::default()
    };
    cx.update(|_, cx| cx.global_mut::<SettingsModel>().0.commands = vec![command.clone()]);
    let item = ItemRef::Movie(movie_named(library, "Salt Road", cx));
    let start = Command::RunProgram(library, vec![item], command);
    cx.update(|window, cx| run(start, window, cx));
    wait_for("dialog-0", cx);
    assert!(!mark.exists());
    agree(cx);
    wait(cx, "it ran", |_, _| fs::exists(&mark).unwrap());
    assert!(commands(cx)[0].is_allowed);

    go(&workspace, Route::library(library), cx);
    let job = |cx: &mut gpui_kit::App| {
        let jobs = LibraryData::global(cx).jobs();
        jobs.iter().find(|job| job.progress.kind == mm_domain::jobs::JobKind::Command).map(|job| job.progress.id.0)
    };
    wait(cx, "the job is listed", move |_, cx| job(cx).is_some());
    cx.dispatch_action(ToggleActivity);
    let button = format!("PushButton output-{}", cx.update(|_, cx| job(cx)).unwrap()).leak();
    wait_for(button, cx);
    click(button, cx);
    wait_for("output", cx);
}
