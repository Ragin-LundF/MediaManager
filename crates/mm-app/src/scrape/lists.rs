//! Gets the movies of the collections that the user's sets are, to show which ones are missing. That is an extra: when
//! it fails, the log has the cause, and the next match tries again.

use std::collections::HashSet;
use std::sync::Arc;

use mm_domain::ids::{ItemRef, MovieSetId};
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::movies::SetMovie;
use mm_providers::{ProviderError, ScrapeLocale};
use mm_store::Store;
use rayon::prelude::*;

use super::Scrape;
use crate::AppEvent;
use crate::app::Core;
use crate::items::Scope;
use crate::jobs::Stop;

/// A set without a list, and the collection it is.
struct Wanted(MovieSetId, ExternalId);

/// The sets without a list among `items`, and those the movies among them are in.
fn wanted(store: &Store, items: &HashSet<ItemRef>) -> Vec<Wanted> {
    let find = || {
        let known = store.set_lists()?;
        let is_wanted = |item| items.contains(&item);
        let sets = store.movie_sets()?.into_iter().filter(|set| {
            !known.contains_key(&set.id)
                && (is_wanted(ItemRef::MovieSet(set.id))
                    || set.movies.iter().any(|movie| is_wanted(ItemRef::Movie(*movie))))
        });
        let wanted = sets.filter_map(|set| {
            let collection = set.ids.into_iter().find(|id| id.provider == Provider::Tmdb)?;
            Some(Wanted(set.id, collection))
        });
        mm_store::Result::Ok(wanted.collect())
    };
    find().unwrap_or_else(|error| {
        tracing::error!(%error, "sets without a list not found");
        Vec::new()
    })
}

/// Stores the answer. `false` when the provider would not answer for other sets either.
fn keep(store: &Store, Wanted(set, collection): &Wanted, answer: Result<Vec<SetMovie>, ProviderError>) -> bool {
    use ProviderError as E;
    match answer {
        Ok(movies) => {
            if let Err(error) = store.save_set_list(*set, collection, &movies) {
                tracing::error!(%error, "the list of a set is not stored");
            }
            true
        }
        Err(error) => {
            tracing::warn!(%error, "no list of the movies of a set");
            !matches!(error, E::MissingKey | E::RejectedKey | E::Offline | E::Unavailable | E::Busy | E::RateLimited)
        }
    }
}

/// For one title the user picked. Nobody waits for the answer, also not when the app ends.
pub fn after_pick(core: &Arc<Core>, item: ItemRef, scope: &Scope, locale: ScrapeLocale) {
    let wanted = wanted(&core.store, &HashSet::from([item])).pop();
    let (Some(wanted), Ok(provider)) = (wanted, core.set_provider()) else { return };
    let (core, library) = (Arc::clone(core), scope.library.id);
    core.jobs.runtime().clone().spawn(async move {
        keep(&core.store, &wanted, provider.set_movies(&wanted.1, &locale).await);
        core.events.send(AppEvent::ItemsChanged(library));
    });
}

impl Scrape<'_> {
    /// One request for each set, after all `items` are done. Only a cancel ends the job here.
    pub fn lists(&self, items: &HashSet<ItemRef>) -> Result<(), Stop> {
        let wanted = wanted(&self.core.store, items);
        if wanted.is_empty() {
            return Ok(());
        }
        let Ok(provider) = self.core.set_provider() else { return Ok(()) };
        let locale = ScrapeLocale::new(&self.scope.library.metadata_language, &self.scope.settings.scrape);
        let result = wanted.par_iter().try_for_each(|wanted| {
            let answer = self.job.wait(provider.set_movies(&wanted.1, &locale)).map_err(Some)?;
            let goes_on = keep(&self.core.store, wanted, answer);
            self.job.items_changed(self.scope.library.id);
            if goes_on { Ok(()) } else { Err(None) }
        });
        result.or_else(|stop| stop.map_or(Ok(()), Err))
    }
}
