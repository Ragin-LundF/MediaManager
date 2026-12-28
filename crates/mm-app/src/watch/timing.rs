//! When changes and time call for a scan.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use mm_domain::ids::{RootId, Timestamp};

use super::folders::Touched;

/// Paths to compare one by one; beyond that a scan is cheaper.
const MAX_PATHS: usize = 100_000;

/// How long no scan starts by itself after one that did not end well, and after changes that the system could not report:
/// both can happen again and again.
pub const PAUSE: Duration = Duration::from_mins(10);

/// How long a change waits for its scan, so that one scan does for many changes.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    /// Without another change.
    pub quiet: Duration,
    /// When changes never stop, as in a long copy.
    pub longest: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self { quiet: Duration::from_secs(10), longest: Duration::from_mins(3) }
    }
}

/// Changes in a library that no scan has seen yet.
pub struct Pending {
    first: Instant,
    last: Instant,
    not_before: Option<Instant>,
    pub everything: bool,
    /// Relative to their root.
    pub paths: HashMap<RootId, HashSet<PathBuf>>,
}

impl Pending {
    pub fn new(now: Instant) -> Self {
        Self { first: now, last: now, not_before: None, everything: false, paths: HashMap::new() }
    }

    pub fn add(&mut self, touched: Touched, now: Instant) {
        self.last = now;
        match touched {
            Touched::Path(root, path) if !self.everything => {
                self.paths.entry(root).or_default().insert(path);
                self.everything = self.paths.values().map(HashSet::len).sum::<usize>() > MAX_PATHS;
            }
            Touched::Path(..) => {}
            Touched::Everything => self.everything = true,
        }
    }

    /// Nobody knows what else has changed.
    pub fn add_unknown(&mut self, now: Instant) {
        self.everything = true;
        self.not_before.get_or_insert(now + PAUSE);
    }

    pub fn due(&self, patience: &Patience) -> Instant {
        let due = (self.last + patience.quiet).min(self.first + patience.longest);
        self.not_before.map_or(due, |earliest| due.max(earliest))
    }
}

/// How long until `interval` has passed since `last`. A clock that was set back does not hold up the scan.
pub fn until_due(last: Timestamp, interval: Duration, clock: Timestamp) -> Duration {
    let passed = u64::try_from(clock.0 - last.0);
    passed.map_or(Duration::ZERO, |passed| interval.saturating_sub(Duration::from_secs(passed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_that_never_stop_are_scanned_all_the_same() {
        let start = Instant::now();
        let patience = Patience::default();
        let mut pending = Pending::new(start);
        assert_eq!(pending.due(&patience), start + patience.quiet);
        for second in 1..=600 {
            pending.add(Touched::Path(RootId(1), "copy.mkv".into()), start + Duration::from_secs(second));
        }
        assert_eq!(pending.due(&patience), start + patience.longest);
    }

    #[test]
    fn an_interval_counts_from_the_last_scan() {
        let hour = Duration::from_hours(1);
        assert_eq!(until_due(Timestamp(1000), hour, Timestamp(1600)), Duration::from_mins(50));
        assert_eq!(until_due(Timestamp(1000), hour, Timestamp(90_000)), Duration::ZERO, "slept through it");
        assert_eq!(until_due(Timestamp(1000), hour, Timestamp(10)), Duration::ZERO, "the clock was wrong before");
    }
}
