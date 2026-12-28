//! What a signal does. In a file of its own, as it reaches the whole process.
#![allow(clippy::unwrap_used, reason = "helpers may panic too")]
#![cfg(unix)]

mod common;

use std::fs;
use std::thread::sleep;
use std::time::Duration;

use common::movies_in;
use mm_domain::commands::UserCommand;
use mm_domain::ids::ItemRef;
use mm_domain::jobs::JobState;
use rustix::process::{Signal, getpid, kill_process};

#[test]
fn a_signal_ends_the_jobs_and_their_programs_but_not_the_process() {
    let (fixture, library) = movies_in(&[("Heat (1995)/a.mkv", "a")]);
    fixture.app.stop_on_signals().unwrap();
    let mark = fixture.path("mark");
    let script = format!("(trap '' TERM; while :; do echo x >> '{}'; sleep 0.05; done) & wait", mark.display());
    let command = UserCommand {
        program: "/bin/sh".into(),
        arguments: vec!["-c".to_owned(), script],
        is_allowed: true,
        ..UserCommand::default()
    };
    let items = vec![ItemRef::Movie(fixture.movie(library, "Heat").id)];
    let job = fixture.app.start_command(library, items, command);
    while !mark.exists() {
        sleep(Duration::from_millis(5));
    }
    kill_process(getpid(), Signal::TERM).unwrap();
    let state = || fixture.app.jobs().iter().find(|status| status.progress.id == job).unwrap().progress.state;
    while state() == JobState::Running {
        sleep(Duration::from_millis(5));
    }
    assert!(state() == JobState::Cancelled && fixture.app.is_stopped());
    let size = fs::metadata(&mark).unwrap().len();
    sleep(Duration::from_millis(300));
    assert_eq!(fs::metadata(&mark).unwrap().len(), size);
}
