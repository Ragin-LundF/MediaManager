use std::collections::BTreeSet;

use mm_domain::ids::{EpisodeId, ItemRef, SeasonId, ShowId};
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::UserState;
use mm_domain::scraped::{ScrapedEpisode, ScrapedShow};
use mm_domain::tv::{Episode, EpisodeOrder, Season, SeasonMetadata};

use super::{Applied, ScrapeOptions, identify, is_other_title};
use crate::app::{Core, now};
use crate::artwork;
use crate::edit::Fields;
use crate::items::{Picked, Scope};
use crate::nfo::NfoMode;
use crate::series::Series;

/// Takes over what the provider said about the picked parts. `is_picked`: the user chose this title, so a locked id does
/// not keep the old one.
pub fn apply(
    core: &Core,
    scope: &Scope,
    id: ShowId,
    picked: &Picked,
    mut scraped: ScrapedShow,
    options: &ScrapeOptions,
    is_picked: bool,
) -> mm_store::Result<Option<Applied>> {
    let _changes = core.change_items();
    let Some(before) = Series::load(&core.store, id)? else { return Ok(None) };
    let mut series = before.clone();
    let mut locks = options.locks(&series.show.locked);
    if is_picked {
        locks.fields.remove(&LockableField::ExternalIds);
    }
    let replaces = picked.show
        && !options.only_empty
        && !locks.contains(LockableField::ExternalIds)
        && is_other_title(&series.show.metadata.ids, &scraped.metadata.ids);
    if replaces {
        forget_old_show(&mut series, options);
    }
    if picked.show {
        let found = std::mem::take(&mut scraped.metadata);
        options.merge(&mut series.show.metadata, |metadata| metadata.merge(found, &locks));
    }
    let all = series.resolve(picked);
    let used = merge_episodes(&mut series, &all, &scraped, options);
    if picked.show {
        update_missing(&mut series, &scraped, &used);
    }
    merge_seasons(&mut series, picked, &scraped, options);

    let gone: Vec<ItemRef> = before
        .episodes
        .iter()
        .filter(|old| series.episodes.iter().all(|episode| episode.id != old.id))
        .map(|old| ItemRef::Episode(old.id))
        .collect();
    core.store.remove_items(&gone)?;
    let problems = series.save(core, scope, Some(&before), NfoMode::Auto, &Picked::default())?;
    let item = ItemRef::Show(id);
    identify::set_review(core, item, false)?;
    core.suggestions.forget(item);
    let orders = match Series::load(&core.store, id)?.filter(|_| options.artwork) {
        // New seasons have their ids now.
        Some(series) => artwork::for_series(scope, &series, &series.resolve(picked), &scraped, None, replaces),
        None => Vec::new(),
    };
    Ok(Some(Applied { problems, orders }))
}

/// Seasons and episodes of the wrong show. They may have no id that tells them from those of the right one.
fn forget_old_show(series: &mut Series, options: &ScrapeOptions) {
    for season in &mut series.seasons {
        season.metadata.forget(&options.locks(&season.locked));
    }
    series.episodes.retain(|episode| !is_untouched(episode));
    for episode in &mut series.episodes {
        // The air date can be all that tells which episode a file is.
        let date = episode.metadata.first_aired.filter(|_| episode.numbers.in_order(series.show.order).is_none());
        episode.metadata.forget(&options.locks(&episode.locked));
        episode.metadata.first_aired = episode.metadata.first_aired.or(date);
    }
}

/// Not in the library, and the user did nothing with it.
fn is_untouched(episode: &Episode) -> bool {
    episode.files.is_empty() && episode.locked == LockedFields::default() && episode.user == UserState::default()
}

/// Position of the provider's data for an episode: by absolute number if it has no other, by number, or by air date.
pub fn find_episode(episode: &Episode, order: EpisodeOrder, scraped: &[ScrapedEpisode]) -> Option<usize> {
    let numbers = &episode.numbers;
    if let (None, Some(absolute)) = (numbers.aired.or(numbers.dvd), numbers.absolute)
        && let Some(position) = scraped.iter().position(|known| known.numbers.absolute == Some(absolute))
    {
        return Some(position);
    }
    if let Some(number) = numbers.in_order(order) {
        return scraped.iter().position(|known| known.numbers.in_order(order) == Some(number));
    }
    let date = episode.metadata.first_aired?;
    let mut same_day = scraped.iter().enumerate().filter(|(_, known)| known.metadata.first_aired == Some(date));
    let (position, _) = same_day.next()?;
    same_day.next().is_none().then_some(position)
}

/// Gives the positions of the scraped episodes the library has already.
fn merge_episodes(
    series: &mut Series,
    picked: &Picked,
    scraped: &ScrapedShow,
    options: &ScrapeOptions,
) -> BTreeSet<usize> {
    let order = series.show.order;
    let mut used = BTreeSet::new();
    for episode in &mut series.episodes {
        let Some(position) = find_episode(episode, order, &scraped.episodes) else { continue };
        used.insert(position);
        if !picked.episodes.contains(&episode.id) || episode.locked.all {
            continue;
        }
        let found = &scraped.episodes[position];
        let locks = options.locks(&episode.locked);
        options.merge(&mut episode.metadata, |metadata| metadata.merge(found.metadata.clone(), &locks));
        let (numbers, known) = (&mut episode.numbers, &found.numbers);
        numbers.aired = numbers.aired.or(known.aired);
        numbers.dvd = numbers.dvd.or(known.dvd);
        numbers.absolute = numbers.absolute.or(known.absolute);
        numbers.display = numbers.display.or(known.display);
    }
    used
}

/// Lists the regular episodes the library lacks, and no longer those the provider dropped.
fn update_missing(series: &mut Series, scraped: &ScrapedShow, used: &BTreeSet<usize>) {
    let order = series.show.order;
    if !scraped.episodes.is_empty() {
        series
            .episodes
            .retain(|episode| !is_untouched(episode) || find_episode(episode, order, &scraped.episodes).is_some());
    }
    for (position, found) in scraped.episodes.iter().enumerate() {
        let is_regular = found.numbers.in_order(order).is_some_and(|number| number.season > 0);
        if is_regular && !used.contains(&position) {
            series.episodes.push(Episode {
                id: EpisodeId::NEW,
                show_id: series.show.id,
                numbers: found.numbers,
                metadata: found.metadata.clone(),
                locked: LockedFields::default(),
                user: UserState::default(),
                source: None,
                added: now(),
                original_filename: None,
                files: Vec::new(),
            });
        }
    }
}

fn merge_seasons(series: &mut Series, picked: &Picked, scraped: &ScrapedShow, options: &ScrapeOptions) {
    if picked.show {
        let used: BTreeSet<u32> = series
            .episodes
            .iter()
            .filter_map(|episode| series.number_of(episode))
            .map(|number| number.season)
            .filter(|number| series.seasons.iter().all(|season| season.number != *number))
            .collect();
        series.seasons.extend(used.into_iter().map(|number| Season {
            id: SeasonId::NEW,
            show_id: series.show.id,
            number,
            metadata: SeasonMetadata::default(),
            locked: LockedFields::default(),
            files: Vec::new(),
        }));
    }
    for season in &mut series.seasons {
        let found = scraped.seasons.iter().find(|found| found.number == season.number);
        if let Some(found) = found.filter(|_| picked.show || picked.seasons.contains(&season.id)) {
            let locks = options.locks(&season.locked);
            options.merge(&mut season.metadata, |metadata| metadata.merge(found.metadata.clone(), &locks));
        }
    }
}
