use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use mm_domain::jobs::ErrorCode;

use super::{JobContext, Stop};

/// Before the second and the third try.
const PAUSES: [Duration; 2] = [Duration::from_millis(500), Duration::from_millis(1500)];
/// After as many items in a row without a connection, there is none for the others either. More than run side by side,
/// because one short failure hits all of those.
const LOST: u32 = 10;

/// The connection of a job: it bridges a short failure, and ends the job when nothing works any more.
pub(crate) struct Connection<'a> {
    job: &'a JobContext,
    /// Items in a row that did not get an answer.
    failures: AtomicU32,
}

impl<'a> Connection<'a> {
    pub fn new(job: &'a JobContext) -> Self {
        Self { job, failures: AtomicU32::new(0) }
    }

    /// Asks for one item. An error that is left concerns only this item.
    pub fn ask<T, E>(
        &self,
        ask: impl AsyncFn() -> Result<T, E>,
        is_offline: impl Fn(&E) -> bool,
    ) -> Result<Result<T, E>, Stop> {
        let mut answer = self.job.wait(ask())?;
        for pause in PAUSES {
            if !answer.as_ref().is_err_and(&is_offline) {
                break;
            }
            self.job.wait(async { tokio::time::sleep(pause).await })?;
            answer = self.job.wait(ask())?;
        }
        if !answer.as_ref().is_err_and(is_offline) {
            self.failures.store(0, Ordering::Relaxed);
        } else if self.failures.fetch_add(1, Ordering::Relaxed) + 1 >= LOST {
            return Err(Stop::failed("", ErrorCode::Network));
        }
        Ok(answer)
    }
}
