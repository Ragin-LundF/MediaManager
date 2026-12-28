//! Follows the library: some time after the last change the offline library gets it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use mm_domain::jobs::JobKind;
use tokio::task::spawn_blocking;
use tokio::time::sleep;

use super::id::has_state;
use super::write::{start, state_of};
use super::{has_library, is_own};
use crate::App;
use crate::app::Core;

enum Target {
    /// It is off, or has everything already.
    Nothing,
    /// Its drive may come back, also when another one is in its place.
    Away,
    There(PathBuf),
}

impl App {
    /// From now on the offline library of the settings is brought up to date: when something has changed since the last
    /// copy, nothing more for `quiet`, no scan or match runs, and `pause` has passed since the last time. To be called once.
    pub fn keep_offline_library(&self, quiet: Duration, pause: Duration) {
        let core = Arc::clone(&self.core);
        self.core.jobs.runtime().spawn(async move {
            let mut done = None;
            loop {
                let count = core.events.change_count();
                if done == Some(count) {
                    core.events.changed().await;
                    continue;
                }
                sleep(quiet).await;
                if core.events.change_count() != count
                    || [JobKind::Scan, JobKind::Scrape].into_iter().any(|kind| core.jobs.has(kind))
                {
                    continue;
                }
                let shared = Arc::clone(&core);
                let target = spawn_blocking(move || target(&shared)).await.unwrap_or(Target::Nothing);
                if let Target::There(folder) = &target {
                    start(&core, folder.clone(), true);
                }
                if !matches!(target, Target::Away) {
                    done = Some(count);
                }
                if !matches!(target, Target::Nothing) {
                    sleep(pause).await;
                }
            }
        });
    }
}

fn target(core: &Core) -> Target {
    match core.store.settings().map(|settings| settings.offline.folder) {
        Ok(Some(folder)) if has_library(&folder) && is_own(&core.folder, &folder) => {
            let is_done = state_of(core).is_ok_and(|state| has_state(&folder, &state));
            if is_done { Target::Nothing } else { Target::There(folder) }
        }
        Ok(Some(_)) => Target::Away,
        Ok(None) => Target::Nothing,
        Err(error) => {
            tracing::error!(%error, "the offline library is not updated");
            Target::Nothing
        }
    }
}
