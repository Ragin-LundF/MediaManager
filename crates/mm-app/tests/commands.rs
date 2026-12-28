//! Commands of the user: when they run, and what they get.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]
#![cfg(unix)]

mod common;

use common::world::movie;
use common::{Fixture, movies_in, scrape, wait};
use mm_app::{Files, ScrapeOptions, WritePreview};
use mm_domain::commands::UserCommand;
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::{ErrorCode, JobKind};

/// Appends its arguments to a file, one line for each run.
fn command(fixture: &Fixture, arguments: &[&str]) -> UserCommand {
    let log = fixture.path("log").display().to_string();
    fixture.write("note.sh", "log=$1; shift; printf '<%s>' \"$@\" >> \"$log\"; echo >> \"$log\"; echo \"noted $#\"\n");
    let script = fixture.path("note.sh").display().to_string();
    let arguments = [script.as_str(), log.as_str()].iter().chain(arguments).map(|text| (*text).to_owned()).collect();
    UserCommand {
        name: "Note".to_owned(),
        program: "/bin/sh".into(),
        arguments,
        is_allowed: true,
        ..UserCommand::default()
    }
}

fn save(fixture: &Fixture, command: UserCommand) {
    let mut settings = wait(fixture.app.settings()).unwrap();
    settings.commands = vec![command];
    wait(fixture.app.save_settings(settings)).unwrap();
}

fn log(fixture: &Fixture) -> String {
    std::fs::read_to_string(fixture.path("log")).unwrap_or_default()
}

fn all(fixture: &Fixture, library: LibraryId) -> Vec<ItemRef> {
    fixture.movies(library).iter().map(|movie| ItemRef::Movie(movie.id)).collect()
}

#[test]
fn each_title_reaches_the_program_as_its_own_arguments() {
    let (fixture, library) =
        movies_in(&[("$(touch x); 'Heat' (1995)/a b.mkv", "a"), ("Ran (1985)/c.mkv", "b"), ("Up (2009)/d.mkv", "c")]);
    for (title, strange) in [("touch x 'Heat'", "$(touch x); \"Heat\""), ("Ran", "-rf")] {
        let before = fixture.movie(library, title);
        let mut after = before.clone();
        strange.clone_into(&mut after.metadata.title);
        wait(fixture.app.save_movie(before, after, Files::AppOnly)).unwrap();
    }
    let run = |command| {
        let job = fixture.app.start_command(library, all(&fixture, library), command);
        (job, fixture.finish(job))
    };

    let (job, errors) = run(command(&fixture, &["{path}", "{year}"]));
    assert_eq!(errors, []);
    let mut lines: Vec<_> = log(&fixture).lines().map(str::to_owned).collect();
    lines.sort();
    let folder = fixture.path("Movies").display().to_string();
    assert_eq!(
        lines,
        [
            format!("<{folder}/$(touch x); 'Heat' (1995)/a b.mkv><1995>"),
            format!("<{folder}/Ran (1985)/c.mkv><1985>"),
            format!("<{folder}/Up (2009)/d.mkv><2009>")
        ]
    );
    assert_eq!(fixture.app.job_output(job).matches("noted 2").count(), 3);

    let script = r#"echo "$MM_TITLE|$MM_YEAR|${MM_PATH##*/}|${MM_FOLDER##*/}|${MM_NFO-none}""#;
    let arguments = vec!["-c".to_owned(), script.to_owned()];
    let (job, errors) = run(UserCommand { arguments, ..command(&fixture, &[]) });
    let output = fixture.app.job_output(job);
    assert!(errors.is_empty() && output.contains("\n-rf|1985|c.mkv|Ran (1985)|none\n"), "{output}");

    let not_allowed = UserCommand { is_allowed: false, ..command(&fixture, &["{path}"]) };
    assert_eq!(run(not_allowed).1, [("Note".to_owned(), ErrorCode::PermissionDenied)]);
    assert_eq!(log(&fixture).lines().count(), 3, "nothing ran");
    let (_, errors) = run(command(&fixture, &["{nfo}"]));
    assert_eq!(errors.iter().filter(|(_, code)| *code == ErrorCode::NotFound).count(), 3, "there is no NFO file");
    let failing = UserCommand { program: "/usr/bin/false".into(), arguments: Vec::new(), ..command(&fixture, &[]) };
    assert_eq!(run(failing).1.iter().filter(|(_, code)| *code == ErrorCode::CommandFailed).count(), 3);
}

#[test]
fn a_command_follows_a_match_and_a_rename_only_when_the_user_wants_it() {
    let (fixture, library) = movies_in(&[("heat.1995.mkv", "a"), ("nobody.knows.mkv", "b")]);
    fixture.world.add_movie(movie("949", "Heat", 1995));
    let note = command(&fixture, &["{year}"]);
    save(&fixture, note.clone());
    scrape(&fixture, library, "heat");
    assert_eq!(log(&fixture), "", "off by default");

    save(&fixture, UserCommand { after_match: true, after_rename: true, is_allowed: false, ..note.clone() });
    scrape(&fixture, library, "Heat");
    assert_eq!(log(&fixture), "", "not allowed");

    save(&fixture, UserCommand { after_match: true, ..note.clone() });
    let match_all = |files| {
        let options = ScrapeOptions::default();
        fixture.finish(fixture.app.start_scrape(library, all(&fixture, library), options, files));
    };
    match_all(Files::AppOnly);
    match_all(Files::Preview(WritePreview::default()));
    assert_eq!(log(&fixture), "", "files stay as they are");
    match_all(Files::Write);
    assert_eq!(log(&fixture), "<1995>\n", "only what was matched");

    save(&fixture, UserCommand { after_rename: true, ..note });
    let items = vec![ItemRef::Movie(fixture.movie(library, "Heat").id)];
    let plan = wait(fixture.app.preview_rename(library, items)).unwrap();
    assert_eq!(plan.items.len(), 1);
    fixture.finish(fixture.app.start_rename(library, plan));
    assert_eq!(log(&fixture), "<1995>\n<1995>\n");
    let commands = fixture.app.jobs().iter().filter(|job| job.progress.kind == JobKind::Command).count();
    assert_eq!(commands, 2);
}
