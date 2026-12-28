//! Programs in a process group of their own, so that everything they start ends with them.

use std::io;
use std::process::{Child, Command, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(10);

/// Ends with its helpers when it is dropped. The program is only waited for after the last signal to its group: until
/// then nobody else can get the number of the group.
pub struct Running {
    pub child: Child,
    /// How long it may tidy up before it is killed.
    grace: Duration,
    is_reaped: bool,
}

impl Drop for Running {
    fn drop(&mut self) {
        if self.is_reaped {
            return;
        }
        if !self.has_ended() {
            self.signal(false);
            let start = Instant::now();
            while start.elapsed() < self.grace && !self.has_ended() {
                thread::sleep(POLL);
            }
        }
        let _ = self.end();
    }
}

impl Running {
    pub fn start(command: &mut Command, grace: Duration) -> io::Result<Self> {
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(command, 0);
        command.spawn().map(|child| Self { child, grace, is_reaped: false })
    }

    /// Ends what is left of the program and its helpers.
    pub fn end(&mut self) -> io::Result<ExitStatus> {
        self.signal(true);
        self.is_reaped = true;
        self.child.wait()
    }

    /// Whether the program itself has ended.
    #[cfg(unix)]
    pub fn has_ended(&mut self) -> bool {
        use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
        let options = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG;
        // An error means that there is nothing to wait for.
        !matches!(waitid(WaitId::Pid(Pid::from_child(&self.child)), options), Ok(None))
    }

    #[cfg(not(unix))]
    pub fn has_ended(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }

    #[cfg(unix)]
    fn signal(&mut self, is_last: bool) {
        use rustix::process::{Pid, Signal, kill_process_group};
        let signal = if is_last { Signal::KILL } else { Signal::TERM };
        // It also fails when nothing but the ended program is left in the group.
        if let Err(error) = kill_process_group(Pid::from_child(&self.child), signal) {
            tracing::debug!(%error, "no signal to a program");
        }
    }

    // shortcut: the helpers stay on Windows; use a job object there when the app is released for it
    #[cfg(not(unix))]
    fn signal(&mut self, _: bool) {
        let _ = self.child.kill();
    }
}
