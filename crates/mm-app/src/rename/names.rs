//! Which items have other names than the templates want, for the lists.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::library::LibraryKind;

use super::plan;
use crate::Result;
use crate::app::Core;
use crate::items::{Picked, Scope, Target};

/// Lists wait for nothing: they show what is known, and load again when it changes.
const QUIET: Duration = Duration::from_millis(300);
/// While a long job goes on.
const LONGEST_WAIT: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(crate) struct WrongNames(Mutex<State>);

#[derive(Default)]
struct State {
    /// Movies, shows and episodes; a show also for its episodes.
    items: Arc<HashSet<(LibraryId, ItemRef)>>,
    /// The change the items are from.
    count: Option<u64>,
    is_in_work: bool,
}

impl WrongNames {
    /// As far as they are known.
    pub fn items(&self) -> Arc<HashSet<(LibraryId, ItemRef)>> {
        Arc::clone(&self.lock().items)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Compares all names again in the background if something changed, and tells the UI when the result is different.
// shortcut: always looks at all libraries, about a second of work for 5,000 movies; keep a count per library when edits
// in large collections cost too much.
pub(crate) fn refresh(core: &Arc<Core>) {
    {
        let mut state = core.wrong_names.lock();
        if state.is_in_work || state.count == Some(core.events.change_count()) || core.jobs.is_closed() {
            return;
        }
        state.is_in_work = true;
    }
    let core = Arc::clone(core);
    core.jobs.runtime().clone().spawn_blocking(move || {
        let _done = Done(&core.wrong_names);
        loop {
            let Some(count) = wait_for_quiet(&core) else { return };
            let found = find(&core).unwrap_or_else(|error| {
                tracing::warn!(%error, "the names cannot be compared");
                HashSet::new()
            });
            let mut state = core.wrong_names.lock();
            let changed: HashSet<LibraryId> =
                state.items.symmetric_difference(&found).map(|(library, _)| *library).collect();
            (state.items, state.count) = (Arc::new(found), Some(count));
            drop(state);
            for library in changed {
                core.events.show_again(library);
            }
            if core.events.change_count() == count {
                return;
            }
        }
    });
}

struct Done<'a>(&'a WrongNames);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.lock().is_in_work = false;
    }
}

/// `None` when the app closes.
fn wait_for_quiet(core: &Core) -> Option<u64> {
    let start = Instant::now();
    let mut count = core.events.change_count();
    loop {
        thread::sleep(QUIET);
        if core.jobs.is_closed() {
            return None;
        }
        let now = core.events.change_count();
        if now == count || start.elapsed() > LONGEST_WAIT {
            return Some(now);
        }
        count = now;
    }
}

fn find(core: &Core) -> Result<HashSet<(LibraryId, ItemRef)>> {
    let store = &core.store;
    let mut wrong = HashSet::new();
    for library in store.libraries()? {
        let scope = Scope::load(store, library.id)?;
        let targets: Vec<Target> = match library.kind {
            LibraryKind::Movies => {
                let movies = store.movie_rows(Some(library.id))?.into_iter().filter(|movie| !movie.hidden);
                movies.map(|movie| Target::Movie(movie.id)).collect()
            }
            LibraryKind::Tv => {
                let whole = || Picked { show: true, ..Picked::default() };
                let shows = store.show_rows(Some(library.id))?.into_iter().filter(|show| !show.hidden);
                shows.map(|show| Target::Show(show.id, whole())).collect()
            }
        };
        for item in plan(store, &scope, &targets)?.items {
            for owner in std::iter::once(item.item).chain(item.also) {
                wrong.insert((library.id, owner));
                wrong.extend(store.show_of(owner)?.map(|show| (library.id, ItemRef::Show(show))));
            }
        }
    }
    Ok(wrong)
}
