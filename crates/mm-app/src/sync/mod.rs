//! Compares what the user watched, rated and owns with Trakt, and takes the watched state over from media servers.
//!
//! First a [`SyncPlan`] says what would change on each side; only [`App::start_sync`] changes something. Nothing is ever
//! removed, neither here nor there.

mod compare;
mod plays;
mod trakt;

use std::sync::{Arc, MutexGuard, PoisonError};

use mm_domain::ids::{ItemRef, JobId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::profile::MediaServer;
use mm_domain::rows::UserDataChange;
use mm_domain::servers::{ServerConnection, ServerUser, SyncDirection};
use mm_providers::{ProviderError, Trakt};
use tokio::sync::Notify;

use crate::app::Core;
use crate::items::{label_of, problem};
use crate::jobs::{JobContext, Stop};
use crate::servers;
use crate::{App, Error, Reply, Result};
pub use compare::{SyncCounts, SyncPlan};
use compare::{Theirs, compare};
use plays::compare_plays;
pub use plays::{NotFound, WhyNotFound};
pub use trakt::LoginState;
use trakt::Session;

const NAME: &str = "Trakt";
/// Items stored at once, so that others get their turn in between.
const BATCH: usize = 500;

/// Ends a comparison that is under way. Copies are for the same one.
#[derive(Debug, Clone, Default)]
pub struct StopComparing(Arc<Notify>);

impl StopComparing {
    pub fn stop(&self) {
        // Remembered, so it may also come first.
        self.0.notify_one();
    }
}

impl App {
    /// Asks Trakt for everything it knows and compares it in the direction of the settings. Not during another sync.
    pub fn plan_trakt_sync(&self) -> Reply<SyncPlan> {
        self.run(|core| {
            let syncs = syncs_so_far(core)?;
            let direction = core.store.settings()?.trakt_direction;
            let session = Session::new(core, None)?;
            let theirs = Theirs {
                watched: session.ask(&async |trakt, token| trakt.watched(token).await)?,
                ratings: session.ask(&async |trakt, token| trakt.ratings(token).await)?,
                collection: if direction.changes_trakt() {
                    session.ask(&async |trakt, token| trakt.collection(token).await)?
                } else {
                    Vec::new()
                },
            };
            Ok(SyncPlan { syncs, ..compare(&core.store.user_data()?, &theirs, direction) })
        })
    }

    /// Asks Kodi what was watched there and compares it. Kodi itself stays as it is. Not during another sync.
    pub fn plan_kodi_import(&self) -> Reply<SyncPlan> {
        self.run(|core| {
            let syncs = syncs_so_far(core)?;
            let connection = core.store.settings()?.servers.remove(&MediaServer::Kodi).unwrap_or_default();
            let client = servers::client(core, MediaServer::Kodi, &connection)?;
            let watched = core.jobs.runtime().block_on(client.watched())?;
            let theirs = Theirs { watched, ..Theirs::default() };
            Ok(SyncPlan { syncs, ..compare(&core.store.user_data()?, &theirs, SyncDirection::FromTrakt) })
        })
    }

    /// Who has an account at Jellyfin or Emby. The settings that were not stored yet count.
    pub fn server_users(&self, server: MediaServer, connection: ServerConnection) -> Reply<Vec<ServerUser>> {
        self.run(move |core| {
            let client = servers::client(core, server, &connection)?;
            Ok(core.jobs.runtime().block_on(client.users())?)
        })
    }

    /// Asks Jellyfin, Emby or Plex what the user of the connection has watched, and compares it. The server stays as it
    /// is. Not during another sync.
    ///
    /// # Errors
    /// `NoServerUser` when Jellyfin or Emby has no such user (any more), `Stopped` after `stop`.
    pub fn plan_server_import(
        &self,
        server: MediaServer,
        connection: ServerConnection,
        stop: StopComparing,
    ) -> Reply<SyncPlan> {
        self.run(move |core| {
            let syncs = syncs_so_far(core)?;
            let client = servers::client(core, server, &connection)?;
            let user = connection.user.map(|user| user.id);
            let ask = async {
                // Or a user that is gone looks like one who has watched nothing.
                if server != MediaServer::Plex {
                    let users = client.users().await?;
                    if !users.iter().any(|known| Some(&known.id) == user.as_ref()) {
                        return Err(Error::NoServerUser);
                    }
                }
                Ok(client.plays(user.as_deref()).await?)
            };
            let plays = core.jobs.runtime().block_on(async {
                tokio::select! {
                    plays = ask => plays,
                    () = stop.0.notified() => Err(Error::Stopped),
                }
            })?;
            Ok(SyncPlan { syncs, ..compare_plays(&core.store.user_data()?, &plays) })
        })
    }

    /// Does what the plan says.
    ///
    /// # Errors
    /// `OtherSync` when another one was started since the comparison. Its plays would be sent twice.
    pub fn start_sync(&self, plan: SyncPlan) -> Result<JobId> {
        let mut syncs = self.core.syncs();
        if plan.syncs != *syncs {
            return Err(Error::OtherSync);
        }
        *syncs += 1;
        let core = Arc::clone(&self.core);
        Ok(self.core.jobs.start(JobKind::Sync, None, move |job| run(&core, &plan, job)))
    }
}

impl Core {
    fn syncs(&self) -> MutexGuard<'_, u64> {
        self.syncs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn syncs_so_far(core: &Core) -> Result<u64> {
    let syncs = core.syncs();
    if core.jobs.has(JobKind::Sync) { Err(Error::OtherSync) } else { Ok(*syncs) }
}

fn run(core: &Core, plan: &SyncPlan, job: &JobContext) -> std::result::Result<(), Stop> {
    let total = plan.here.len() + plan.plays.len() + plan.ratings.len() + plan.owned.len();
    let total = u32::try_from(total).ok();
    let mut done = 0;
    job.set_progress(0, total, String::new);
    let mut advance = |count: usize| {
        done += u32::try_from(count).unwrap_or(u32::MAX);
        job.set_progress(done, total, String::new);
    };
    for changes in plan.here.chunks(BATCH) {
        job.check()?;
        for item in take_over(core, changes)? {
            job.report(problem(item, &label_of(&core.store, item), ErrorCode::ChangedMeanwhile));
        }
        advance(changes.len());
        // After each batch, as the job may be cancelled before the next one.
        for library in &plan.libraries {
            job.items_changed(*library);
        }
    }
    if plan.plays.is_empty() && plan.ratings.is_empty() && plan.owned.is_empty() {
        return Ok(());
    }
    let session = Session::new(core, Some(job)).map_err(|error| Stop::from_error(NAME, &error))?;
    let mut unknown = 0;
    let mut note = |count: usize, answer: Result<usize>| -> std::result::Result<bool, Stop> {
        advance(count);
        match answer {
            Ok(count) => unknown += count,
            Err(Error::Provider(ProviderError::AccountLimit)) => {
                job.report(ItemError { item: None, label: NAME.to_owned(), code: ErrorCode::AccountLimit });
                return Ok(false);
            }
            Err(error) => {
                job.check()?;
                return Err(Stop::from_error(NAME, &error));
            }
        }
        Ok(true)
    };
    for plays in plan.plays.chunks(Trakt::MOST_AT_ONCE) {
        job.check()?;
        if !note(plays.len(), session.ask(&async |trakt, token| trakt.add_plays(token, plays).await))? {
            break;
        }
    }
    for ratings in plan.ratings.chunks(Trakt::MOST_AT_ONCE) {
        job.check()?;
        if !note(ratings.len(), session.ask(&async |trakt, token| trakt.add_ratings(token, ratings).await))? {
            break;
        }
    }
    // Last, because the collection of a free account is soon full.
    for owned in plan.owned.chunks(Trakt::MOST_AT_ONCE) {
        job.check()?;
        if !note(owned.len(), session.ask(&async |trakt, token| trakt.add_to_collection(token, owned).await))? {
            break;
        }
    }
    if unknown > 0 {
        job.report(ItemError { item: None, label: format!("{NAME} ({unknown})"), code: ErrorCode::NoMatch });
    }
    Ok(())
}

/// The one place where watched state and ratings of other services come in. Only the database changes: an NFO file gets
/// them the next time it is written for another reason.
fn take_over(core: &Core, changes: &[UserDataChange]) -> mm_store::Result<Vec<ItemRef>> {
    let _changes = core.change_items();
    core.store.save_user_data(changes)
}
