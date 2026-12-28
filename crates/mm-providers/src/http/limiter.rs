//! Keeps the number of requests to one host within its limits.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::{Semaphore, SemaphorePermit};
use tokio::time::{Instant, sleep_until};

use crate::error::ProviderError;

/// Longer pauses fail at once, so a job reports the problem instead of standing still.
const MAX_PAUSE: Duration = Duration::from_mins(1);

#[derive(Debug, Clone, Copy)]
pub struct RateLimit {
    pub concurrent: usize,
    pub requests: usize,
    pub per: Duration,
}

pub struct Limiter {
    rate: RateLimit,
    slots: Semaphore,
    /// Start times of the last requests. Held while waiting, so requests start in the order they came.
    started: tokio::sync::Mutex<VecDeque<Instant>>,
    paused_until: Mutex<Option<Instant>>,
}

impl Limiter {
    pub fn new(rate: RateLimit) -> Self {
        Self {
            rate,
            slots: Semaphore::new(rate.concurrent),
            started: tokio::sync::Mutex::default(),
            paused_until: Mutex::default(),
        }
    }

    /// Waits until a request may start. It counts as running until the permit is dropped.
    pub async fn acquire(&self) -> Result<SemaphorePermit<'_>, ProviderError> {
        let permit = self.slots.acquire().await.expect("the semaphore is never closed");
        let mut started = self.started.lock().await;
        loop {
            let now = Instant::now();
            while started.front().is_some_and(|start| *start + self.rate.per <= now) {
                started.pop_front();
            }
            let paused_until = self.paused_until().filter(|until| *until > now);
            if paused_until.is_some_and(|until| until > now + MAX_PAUSE) {
                return Err(ProviderError::RateLimited);
            }
            let window_free_at =
                (started.len() >= self.rate.requests).then(|| started.front().map(|start| *start + self.rate.per));
            let Some(wait_until) = paused_until.max(window_free_at.flatten()) else {
                started.push_back(now);
                return Ok(permit);
            };
            sleep_until(wait_until).await;
        }
    }

    /// Holds back all requests to the host, as it asked for.
    pub fn pause(&self, duration: Duration) {
        // A day is as good as forever and cannot overflow.
        let until = Instant::now() + duration.min(Duration::from_hours(24));
        let mut paused = self.paused_until.lock().unwrap_or_else(PoisonError::into_inner);
        *paused = (*paused).max(Some(until));
    }

    fn paused_until(&self) -> Option<Instant> {
        *self.paused_until.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: RateLimit = RateLimit { concurrent: 2, requests: 3, per: Duration::from_secs(10) };

    #[tokio::test(start_paused = true)]
    async fn a_burst_is_allowed_then_the_window_is_kept() {
        let limiter = Limiter::new(RATE);
        let begin = Instant::now();
        for _ in 0..3 {
            drop(limiter.acquire().await.unwrap());
        }
        assert_eq!(begin.elapsed(), Duration::ZERO);
        drop(limiter.acquire().await.unwrap());
        assert!(begin.elapsed() >= Duration::from_secs(10));
    }

    #[tokio::test(start_paused = true)]
    async fn a_dropped_request_frees_its_place() {
        let limiter = Limiter::new(RATE);
        let first = limiter.acquire().await.unwrap();
        let _second = limiter.acquire().await.unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(60), limiter.acquire()).await.is_err());
        drop(first);
        assert!(limiter.acquire().await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn a_pause_holds_everything_back_but_a_long_one_fails() {
        let limiter = Limiter::new(RATE);
        let begin = Instant::now();
        limiter.pause(Duration::from_secs(5));
        limiter.pause(Duration::from_secs(1));
        drop(limiter.acquire().await.unwrap());
        assert!(begin.elapsed() >= Duration::from_secs(5));

        limiter.pause(Duration::MAX);
        assert_eq!(limiter.acquire().await.err(), Some(ProviderError::RateLimited));
    }
}
