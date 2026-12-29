//! Runs a program with a time limit, an output limit and a cancel flag.

use std::io::Read;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::ProbeError;

const POLL: Duration = Duration::from_millis(10);

/// The standard output, and how the program ended.
pub fn capture(
    mut command: Command,
    timeout: Duration,
    max_bytes: usize,
    cancel: &AtomicBool,
) -> Result<(ExitStatus, Vec<u8>), ProbeError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(ProbeError::Cancelled);
    }
    let deadline = Instant::now() + timeout;
    let mut child =
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(ProbeError::Start)?;
    let (sender, receiver) = mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            // Dropping the pipe after the limit ends a program that keeps writing.
            let read = stdout.take(max_bytes as u64 + 1).read_to_end(&mut bytes);
            let _ = sender.send(read.map(|_| bytes));
        });
    }

    let mut output = None;
    let result = loop {
        if output.is_none() {
            output = receiver.recv_timeout(POLL).ok();
        } else {
            thread::sleep(POLL);
        }
        if output.as_ref().is_some_and(|read| read.as_ref().is_ok_and(|bytes| bytes.len() > max_bytes)) {
            break Err(ProbeError::TooLarge);
        }
        if output.is_some() {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let output = output.take().unwrap_or(Ok(Vec::new()));
                    break output.map(|bytes| (status, bytes)).map_err(ProbeError::Io);
                }
                Ok(None) => {}
                Err(error) => break Err(error.into()),
            }
        }
        if cancel.load(Ordering::Relaxed) {
            break Err(ProbeError::Cancelled);
        }
        if Instant::now() >= deadline {
            break Err(ProbeError::Timeout);
        }
    };
    if result.is_err() {
        // Both fail harmlessly if the process has already ended.
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
