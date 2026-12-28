use std::collections::{BTreeSet, HashMap, HashSet};

use mm_domain::ids::{EpisodeId, ItemRef, SeasonId};
use mm_domain::jobs::ErrorCode;
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::UserState;
use mm_domain::scraped::{ScrapedEpisode, ScrapedShow};
use mm_domain::tv::{Episode, EpisodeNumber, EpisodeNumbers, EpisodeOrder, Season, SeasonMetadata};

use super::meanwhile::is_other_show;
use super::sources::put_main_first;
use super::{Applied, ScrapeOptions, Title, identify, is_other_pick, is_other_title};
use crate::app::{Core, now};
use crate::artwork;
use crate::edit::Fields;
use crate::items::{Picked, Scope};
use crate::nfo::NfoMode;
use crate::series::Series;

/// Takes over what the provider said about the picked parts. `asked` is the show as it was when the provider was asked:
/// what the user changed since stays. `is_picked`: the user chose this title, so a locked id does not keep the old one.
/// The caller holds `Core::change_items`.
pub fn apply(
    core: &Core,
    scope: &Scope,
    asked: &Series,
    picked: &Picked,
    mut scraped: ScrapedShow,
    options: &ScrapeOptions,
    is_picked: bool,
) -> mm_store::Result<Result<Applied, ErrorCode>> {
    let Some(before) = Series::load(&core.store, asked.show.id)? else { return Ok(Err(ErrorCode::NotFound)) };
    if before.show.locked.all || !is_picked && is_other_show(&asked.show, &before.show) {
        return Ok(Err(ErrorCode::ChangedMeanwhile));
    }
    let mut series = before.clone();
    // Other ids by now: a job matched another title meanwhile, and nothing of that belongs to the picked one.
    let is_rematched = is_picked && before.show.metadata.ids != asked.show.metadata.ids;
    let asked = if is_rematched { &before } else { asked };
    let parts = Parts::new(asked, &before, options);
    let mut locks = options.locks(&series.show.locked);
    locks.fields.extend(series.show.metadata.changed_since(&asked.show.metadata));
    if is_picked {
        locks.fields.remove(&LockableField::ExternalIds);
    }
    let ids = scraped.metadata.ids.clone();
    let is_other = if is_picked { is_other_pick } else { is_other_title };
    let is_other =
        picked.show && !locks.contains(LockableField::ExternalIds) && is_other(&series.show.metadata.ids, &ids);
    let replaces = is_other && !options.only_empty;
    if is_other {
        forget_alternative(&mut series);
    }
    if replaces {
        let title = series.show.metadata.title.clone();
        series.show.metadata.forget(&locks);
        series.show.metadata.title = title;
        forget_old_show(&mut series, &parts);
    }
    if picked.show {
        let found = std::mem::take(&mut scraped.metadata);
        options.merge(&mut series.show.metadata, |metadata| {
            metadata.merge(found, &locks);
            put_main_first(&mut metadata.ratings, &scope.settings.scrape, &locks);
        });
    }
    if is_picked && is_other {
        series.show.metadata.ids = ids;
    }
    let all = series.resolve(picked);
    let used = merge_episodes(&mut series, &all, &scraped, options, &parts);
    if picked.show {
        update_missing(&mut series, &scraped, &used, &parts);
    }
    merge_seasons(&mut series, picked, &scraped, options, &parts);

    let gone: Vec<ItemRef> = before
        .episodes
        .iter()
        .filter(|old| series.episodes.iter().all(|episode| episode.id != old.id))
        .map(|old| ItemRef::Episode(old.id))
        .collect();
    core.store.remove_items(&gone)?;
    let problems = series.save(core, scope, Some(&before), NfoMode::Auto, &Picked::default())?;
    let show = before.show.id;
    let item = ItemRef::Show(show);
    if is_picked {
        core.matches.remember(core, item, Title::Show(Box::new(before)))?;
    }
    identify::set_review(core, item, false)?;
    core.suggestions.forget(item);
    let orders = match Series::load(&core.store, show)?.filter(|_| options.artwork && core.changes_files()) {
        // New seasons have their ids now.
        Some(series) => artwork::for_series(scope, &series, &series.resolve(picked), &scraped, None, replaces),
        None => Vec::new(),
    };
    Ok(Ok(Applied { problems, orders }))
}

/// What the scrape leaves alone in seasons and episodes: locked and skipped fields, and those the user changed while the
/// provider was asked.
struct Parts {
    seasons: HashMap<SeasonId, LockedFields>,
    episodes: HashMap<EpisodeId, LockedFields>,
    /// Changed while the provider was asked.
    edited: HashSet<EpisodeId>,
}

impl Parts {
    fn new(asked: &Series, now: &Series, options: &ScrapeOptions) -> Self {
        let mut parts = Self { seasons: HashMap::new(), episodes: HashMap::new(), edited: HashSet::new() };
        for season in &now.seasons {
            let mut locks = options.locks(&season.locked);
            if let Some(old) = asked.seasons.iter().find(|old| old.id == season.id) {
                locks.fields.extend(season.metadata.changed_since(&old.metadata));
            }
            parts.seasons.insert(season.id, locks);
        }
        let asked: HashMap<EpisodeId, &Episode> = asked.episodes.iter().map(|old| (old.id, old)).collect();
        for episode in &now.episodes {
            let mut locks = options.locks(&episode.locked);
            if let Some(old) = asked.get(&episode.id) {
                let changed = episode.metadata.changed_since(&old.metadata);
                if !changed.is_empty() || episode.numbers != old.numbers {
                    parts.edited.insert(episode.id);
                }
                locks.fields.extend(changed);
            }
            parts.episodes.insert(episode.id, locks);
        }
        parts
    }

    /// Not in the library, and the user did nothing with it.
    fn is_untouched(&self, episode: &Episode) -> bool {
        episode.files.is_empty()
            && episode.locked == LockedFields::default()
            && episode.user == UserState::default()
            && !self.edited.contains(&episode.id)
    }
}

/// An alternative order is one of the old title. The files keep their numbers.
fn forget_alternative(series: &mut Series) {
    if series.show.alternative.take().is_some() {
        series.show.order = EpisodeOrder::Aired;
        for episode in &mut series.episodes {
            episode.numbers = EpisodeNumbers { aired: episode.numbers.alternative, ..EpisodeNumbers::default() };
        }
    }
}

/// Seasons and episodes of the wrong show. They may have no id that tells them from those of the right one.
fn forget_old_show(series: &mut Series, parts: &Parts) {
    for season in &mut series.seasons {
        season.metadata.forget(&parts.seasons[&season.id]);
    }
    series.episodes.retain(|episode| !parts.is_untouched(episode));
    for episode in &mut series.episodes {
        // The air date can be all that tells which episode a file is.
        let date = episode.metadata.first_aired.filter(|_| episode.numbers.in_order(series.show.order).is_none());
        episode.metadata.forget(&parts.episodes[&episode.id]);
        episode.metadata.first_aired = episode.metadata.first_aired.or(date);
    }
}

/// Position of the provider's data for an episode: by absolute number if it has no other, by number, or by air date.
pub fn find_episode(episode: &Episode, order: EpisodeOrder, scraped: &[ScrapedEpisode]) -> Option<usize> {
    let numbers = &episode.numbers;
    // Whoever does not know the alternative order counts as usual.
    let is_usual = scraped.iter().all(|known| known.numbers.alternative.is_none());
    let order = if order == EpisodeOrder::Alternative && is_usual { EpisodeOrder::Aired } else { order };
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
    parts: &Parts,
) -> BTreeSet<usize> {
    let order = series.show.order;
    let with_files = series.episodes.iter().filter(|episode| !episode.files.is_empty());
    let taken: HashSet<EpisodeNumber> = with_files.filter_map(|episode| series.number_of(episode)).collect();
    let mut used = BTreeSet::new();
    for episode in &mut series.episodes {
        let Some(position) = find_episode(episode, order, &scraped.episodes) else { continue };
        used.insert(position);
        if !picked.episodes.contains(&episode.id) || episode.locked.all {
            continue;
        }
        let found = &scraped.episodes[position];
        // It lost its number to another file when the order changed.
        let is_same = found.metadata.ids.iter().any(|id| episode.metadata.ids.contains(id));
        let is_taken = found.numbers.in_order(order).is_some_and(|number| taken.contains(&number));
        if is_same && is_taken && episode.numbers.in_order(order).is_none() {
            continue;
        }
        let locks = &parts.episodes[&episode.id];
        options.merge(&mut episode.metadata, |metadata| metadata.merge(found.metadata.clone(), locks));
        let (numbers, known) = (&mut episode.numbers, &found.numbers);
        // Which episode has a number in an alternative order can change.
        numbers.aired = known.alternative.and(known.aired).or(numbers.aired).or(known.aired);
        numbers.dvd = numbers.dvd.or(known.dvd);
        numbers.absolute = numbers.absolute.or(known.absolute);
        numbers.display = numbers.display.or(known.display);
    }
    used
}

/// Lists the regular episodes the library lacks, and no longer those the provider dropped.
fn update_missing(series: &mut Series, scraped: &ScrapedShow, used: &BTreeSet<usize>, parts: &Parts) {
    let order = series.show.order;
    if !scraped.episodes.is_empty() {
        series.episodes.retain(|episode| {
            !parts.is_untouched(episode) || find_episode(episode, order, &scraped.episodes).is_some()
        });
    }
    add_missing(series, scraped, used);
}

/// Lists the regular episodes of the provider whose positions are not in `used`.
pub fn add_missing(series: &mut Series, scraped: &ScrapedShow, used: &BTreeSet<usize>) {
    let order = series.show.order;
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

fn merge_seasons(series: &mut Series, picked: &Picked, scraped: &ScrapedShow, options: &ScrapeOptions, parts: &Parts) {
    if picked.show {
        add_seasons(series);
    }
    for season in &mut series.seasons {
        let found = scraped.seasons.iter().find(|found| found.number == season.number);
        if let Some(found) = found.filter(|_| picked.show || picked.seasons.contains(&season.id)) {
            let locks = parts.seasons.get(&season.id).cloned().unwrap_or_else(|| options.locks(&season.locked));
            options.merge(&mut season.metadata, |metadata| metadata.merge(found.metadata.clone(), &locks));
        }
    }
}

/// Adds the seasons that have episodes and are not listed yet.
pub fn add_seasons(series: &mut Series) {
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
