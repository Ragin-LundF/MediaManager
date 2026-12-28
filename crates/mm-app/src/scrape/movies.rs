use mm_domain::ids::{ItemRef, MovieId};
use mm_domain::locks::LockableField;
use mm_domain::scraped::ScrapedMovie;

use super::{Applied, ScrapeOptions, identify, is_other_title};
use crate::app::Core;
use crate::artwork;
use crate::items::Scope;
use crate::nfo::{NfoMode, save_movie};
use crate::sets::Sets;

/// Takes over what the provider said. `is_picked`: the user chose this title, so a locked id does not keep the old one.
pub fn apply(
    core: &Core,
    scope: &Scope,
    id: MovieId,
    scraped: ScrapedMovie,
    options: &ScrapeOptions,
    is_picked: bool,
) -> mm_store::Result<Option<Applied>> {
    let _changes = core.change_items();
    let Some(mut movie) = core.store.movie(id)? else { return Ok(None) };
    let mut locks = options.locks(&movie.locked);
    if is_picked {
        locks.fields.remove(&LockableField::ExternalIds);
    }
    let replaces = !options.only_empty
        && is_other_title(&movie.metadata.ids, &scraped.metadata.ids)
        && !locks.contains(LockableField::ExternalIds);
    options.merge(&mut movie.metadata, |metadata| metadata.merge(scraped.metadata, &locks));
    Sets::load(&core.store)?.link(&core.store, &mut movie)?;
    let orders =
        if options.artwork { artwork::for_movie(scope, &movie, &scraped.artwork, None, replaces) } else { Vec::new() };
    let problems = save_movie(core, scope, movie, NfoMode::Auto)?;
    let item = ItemRef::Movie(id);
    identify::set_review(core, item, false)?;
    core.suggestions.forget(item);
    Ok(Some(Applied { problems, orders }))
}
