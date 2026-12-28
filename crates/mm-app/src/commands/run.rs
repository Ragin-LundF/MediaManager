//! Runs a program with a time limit and a cancel flag, and keeps the end of what it writes.

use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::process::Running;

const POLL: Duration = Duration::from_millis(10);
/// To tidy up, before the program is ended for good. What left its group can hold its output as long.
const GRACE: Duration = Duration::from_secs(2);
/// Of the output of one run.
const MOST_OUTPUT: usize = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum End {
    /// Whether the program reported success.
    Exit(bool),
    TimedOut,
    Cancelled,
}

/// `facts` are variables of its environment. When it ends, also what it left in the background does.
pub fn run(
    program: &Path,
    arguments: &[String],
    facts: &[(&str, Option<&str>)],
    limit: Duration,
    cancel: &AtomicBool,
) -> io::Result<(End, String)> {
    let mut command = Command::new(program);
    command.args(arguments).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (name, fact) in facts {
        match fact {
            Some(fact) => command.env(name, fact),
            None => command.env_remove(name),
        };
    }
    let mut running = Running::start(&mut command, GRACE)?;
    let output = Arc::new(Mutex::new(Vec::new()));
    let readers = [
        running.child.stdout.take().map(|pipe| keep_reading(pipe, &output)),
        running.child.stderr.take().map(|pipe| keep_reading(pipe, &output)),
    ];
    let end = wait(running, limit, cancel);
    let start = Instant::now();
    while readers.iter().flatten().any(|reader| !reader.is_finished()) && start.elapsed() < GRACE {
        thread::sleep(POLL);
    }
    let output = output.lock().unwrap_or_else(PoisonError::into_inner);
    Ok((end?, readable(&output)))
}

fn wait(mut running: Running, limit: Duration, cancel: &AtomicBool) -> io::Result<End> {
    let start = Instant::now();
    while !running.has_ended() {
        if cancel.load(Ordering::Relaxed) {
            return Ok(End::Cancelled);
        }
        if start.elapsed() >= limit {
            return Ok(End::TimedOut);
        }
        thread::sleep(POLL);
    }
    running.end().map(|status| End::Exit(status.success()))
}

/// Goes on to the end, or a program that writes much would wait forever.
fn keep_reading(mut pipe: impl Read + Send + 'static, output: &Arc<Mutex<Vec<u8>>>) -> thread::JoinHandle<()> {
    let output = Arc::clone(output);
    thread::spawn(move || {
        let mut part = [0; 8 * 1024];
        while let Ok(length @ 1..) = pipe.read(&mut part) {
            let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
            output.extend_from_slice(&part[..length]);
            let surplus = output.len().saturating_sub(MOST_OUTPUT);
            output.drain(..surplus);
        }
    })
}

/// Without the signs that move a cursor or change colours.
fn readable(output: &[u8]) -> String {
    let text = String::from_utf8_lossy(output).replace("\r\n", "\n");
    let mut text: String = text.chars().filter(|sign| !sign.is_control() || matches!(sign, '\n' | '\t')).collect();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

#[cfg(unix)]
#[cfg(test)]
mod tests {
    use super::*;

    fn shell(script: &str, limit: Duration, cancel: &AtomicBool) -> (End, String) {
        run(Path::new("/bin/sh"), &["-c".to_owned(), script.to_owned()], &[], limit, cancel).unwrap()
    }

    const LONG: Duration = Duration::from_mins(1);

    #[test]
    fn the_end_and_the_output_of_a_program_are_known() {
        let no = AtomicBool::new(false);
        assert_eq!(shell("echo out; echo err >&2", LONG, &no).0, End::Exit(true));
        assert_eq!(shell("printf '\\033[1mbold'; exit 3", LONG, &no), (End::Exit(false), "[1mbold\n".to_owned()));
        let (end, output) = shell("yes 0123456789 | head -c 1000000; echo; echo last", LONG, &no);
        assert_eq!(end, End::Exit(true));
        assert!(output.len() <= MOST_OUTPUT && output.ends_with("last\n"));
        assert!(run(Path::new("/no/such/program"), &[], &[], LONG, &no).is_err());
    }

    #[test]
    fn a_program_ends_with_everything_it_started() {
        let folder = tempfile::tempdir().unwrap();
        let mark = folder.path().join("alive");
        // The inner one ignores the friendly signal.
        let script =
            format!("sh -c 'trap \"\" TERM; while :; do echo x >> \"{}\"; sleep 0.05; done' & wait", mark.display());
        assert_eq!(shell(&script, Duration::from_millis(300), &AtomicBool::new(false)).0, End::TimedOut);
        let size = std::fs::metadata(&mark).unwrap().len();
        thread::sleep(Duration::from_millis(300));
        assert_eq!(std::fs::metadata(&mark).unwrap().len(), size);
        let script = format!("(while :; do echo x >> \"{}\"; sleep 0.05; done) & sleep 0.2", mark.display());
        assert_eq!(shell(&script, LONG, &AtomicBool::new(false)).0, End::Exit(true));
        let size = std::fs::metadata(&mark).unwrap().len();
        thread::sleep(Duration::from_millis(300));
        assert_eq!(std::fs::metadata(&mark).unwrap().len(), size, "nothing stays in the background");
        assert_eq!(shell("sleep 60", LONG, &AtomicBool::new(true)).0, End::Cancelled);
    }
}
