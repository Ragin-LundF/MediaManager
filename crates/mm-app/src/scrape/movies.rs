use mm_domain::ids::ItemRef;
use mm_domain::jobs::ErrorCode;
use mm_domain::locks::LockableField;
use mm_domain::movies::Movie;
use mm_domain::scraped::ScrapedMovie;

use super::meanwhile::is_other_movie;
use super::sources::put_main_first;
use super::{Applied, ScrapeOptions, Title, identify, is_other_pick, is_other_title};
use crate::app::Core;
use crate::artwork;
use crate::edit::Fields;
use crate::items::Scope;
use crate::nfo::{NfoMode, save_movie};
use crate::sets::Sets;

/// Takes over what the provider said. `asked` is the movie as it was when the provider was asked: what the user changed
/// since stays. `is_picked`: the user chose this title, so a locked id does not keep the old one. The caller holds
/// `Core::change_items`.
pub fn apply(
    core: &Core,
    scope: &Scope,
    asked: &Movie,
    scraped: ScrapedMovie,
    options: &ScrapeOptions,
    is_picked: bool,
) -> mm_store::Result<Result<Applied, ErrorCode>> {
    let Some(mut movie) = core.store.movie(asked.id)? else { return Ok(Err(ErrorCode::NotFound)) };
    if movie.locked.all || !is_picked && is_other_movie(asked, &movie) {
        return Ok(Err(ErrorCode::ChangedMeanwhile));
    }
    let before = is_picked.then(|| movie.clone());
    // Other ids by now: a job matched another title meanwhile, and nothing of that belongs to the picked one.
    let asked = before.as_ref().filter(|now| now.metadata.ids != asked.metadata.ids).unwrap_or(asked);
    let mut locks = options.locks(&movie.locked);
    locks.fields.extend(movie.metadata.changed_since(&asked.metadata));
    if is_picked {
        locks.fields.remove(&LockableField::ExternalIds);
    }
    let ids = scraped.metadata.ids.clone();
    let is_other = if is_picked { is_other_pick } else { is_other_title };
    let is_other = is_other(&movie.metadata.ids, &ids) && !locks.contains(LockableField::ExternalIds);
    let replaces = is_other && !options.only_empty;
    if replaces {
        let title = movie.metadata.title.clone();
        movie.metadata.forget(&locks);
        movie.metadata.title = title;
    }
    options.merge(&mut movie.metadata, |metadata| {
        metadata.merge(scraped.metadata, &locks);
        put_main_first(&mut metadata.ratings, &scope.settings.scrape, &locks);
    });
    if is_picked && is_other {
        movie.metadata.ids = ids;
    }
    Sets::load(&core.store)?.link(&core.store, &mut movie)?;
    let orders = if options.artwork && core.changes_files() {
        artwork::for_movie(scope, &movie, &scraped.artwork, None, replaces)
    } else {
        Vec::new()
    };
    let problems = save_movie(core, scope, movie, NfoMode::Auto)?;
    let item = ItemRef::Movie(asked.id);
    if let Some(before) = before {
        core.matches.remember(core, item, Title::Movie(Box::new(before)))?;
    }
    identify::set_review(core, item, false)?;
    core.suggestions.forget(item);
    Ok(Ok(Applied { problems, orders }))
}
