//! Which episode a file is: by another order of the episodes of a show, or because the user says so.
//!
//! Only numbers and metadata change. What belongs to a file goes with it: what the user noted, locks, images and the
//! file name. Both survive a scan because it knows episodes by their files.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use mm_domain::files::FileRole;
use mm_domain::ids::{EpisodeId, ItemRef, SeasonId, ShowId};
use mm_domain::jobs::ItemError;
use mm_domain::locks::LockedFields;
use mm_domain::metadata::UserState;
use mm_domain::scraped::{ScrapedEpisode, ScrapedShow};
use mm_domain::tv::{AlternativeOrder, Episode, EpisodeNumber, EpisodeNumbers, EpisodeOrder};
use mm_providers::ProviderError;

use crate::app::Core;
use crate::edit::Fields;
use crate::items::{Picked, Scope};
use crate::nfo::NfoMode;
use crate::preview::with_files;
use crate::scan::merge_user;
use crate::scrape::{Fetched, Sources, add_missing, add_seasons, find_episode, is_other_title};
use crate::series::Series;
use crate::{App, AppEvent, Error, Files, Reply, Result};

/// The order of the episodes a show shall have.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OrderChoice {
    pub order: EpisodeOrder,
    /// Goes with [`EpisodeOrder::Alternative`], else `None`.
    pub alternative: Option<AlternativeOrder>,
    /// The files are named by another order than this one: each stays the episode it is and gets its number in the new
    /// order. Otherwise the numbers stay, and files can become other episodes.
    pub keeps_episodes: bool,
}

/// What happens to the episodes in the files of a show.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EpisodeChanges {
    /// By the new number.
    pub files: Vec<FileEpisodes>,
    /// How many files stay as they are.
    pub unchanged: usize,
    /// How many files have episodes that are locked as a whole and so keep their number and texts.
    pub locked: usize,
    /// The seasons with images, which stay with their number and may not fit any more. Only for another order.
    pub seasons_with_images: Vec<u32>,
    /// Files that could not be written.
    pub problems: Vec<ItemError>,
}

/// A video and what is in it.
#[derive(Debug, Clone, PartialEq)]
pub struct FileEpisodes {
    pub video: PathBuf,
    pub before: Vec<NumberedTitle>,
    pub after: Vec<NumberedTitle>,
}

/// An episode in the order of the show.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct NumberedTitle {
    /// `None` when the episode is not in that order.
    pub number: Option<EpisodeNumber>,
    pub title: String,
}

impl App {
    /// The orders that the main metadata source has for a show besides the usual one. Empty without a match.
    pub fn episode_orders(&self, show: ShowId) -> Reply<Vec<AlternativeOrder>> {
        self.run(move |core| {
            let show = core.store.show(show)?.ok_or(Error::NotFound)?;
            if show.metadata.ids.is_empty() {
                return Ok(Vec::new());
            }
            let sources = Sources::new(core, &Scope::load(&core.store, show.library_id)?, ItemRef::Show(show.id));
            let orders = sources.main()?.orders(&show.metadata.ids, sources.locale());
            Ok(core.jobs.runtime().block_on(orders)?)
        })
    }

    /// Changes the order of the episodes of a show. With [`Files::Preview`] it tells what would change. Fails with
    /// [`Error::FilesChanged`] when that is not what the user was `shown`, and with [`Error::Locked`] when the show is
    /// locked as a whole.
    pub fn set_episode_order(
        &self,
        show: ShowId,
        shown: Option<EpisodeChanges>,
        choice: OrderChoice,
        files: Files,
    ) -> Reply<EpisodeChanges> {
        self.run(move |core| {
            let ask = || ask(core, show, choice.alternative.as_ref());
            change(core, show, ask, &files, shown.as_ref(), |core, scope, before, answer| {
                let mut change = Change::new(before, answer);
                change.series.show.order = choice.order;
                change.series.show.alternative.clone_from(&choice.alternative);
                let rows = core.store.episode_rows(show)?;
                let unwanted = rows.iter().filter(|row| row.not_collecting).map(|row| row.id).collect();
                change.reorder(&choice, &scope.settings.scan.bad_words, &unwanted);
                Ok(change)
            })
        })
    }

    /// Makes the files of these episodes the episodes with other numbers of the same show. One episode of each file is
    /// enough; it stands for all in it. Fails with [`Error::NumberTaken`] when a number is that of another file, and with
    /// [`Error::Locked`] or [`Error::EpisodeLocked`] when that would touch what is locked as a whole. Without an answer
    /// of the source only the numbers change, and the next match brings the rest.
    pub fn renumber_episodes(
        &self,
        show: ShowId,
        numbers: Vec<(EpisodeId, Vec<EpisodeNumber>)>,
        files: Files,
    ) -> Reply<EpisodeChanges> {
        self.run(move |core| {
            let alternative = core.store.show(show)?.ok_or(Error::NotFound)?.alternative;
            let ask = || {
                Ok(ask(core, show, alternative.as_ref()).unwrap_or_else(|error| {
                    tracing::warn!(%error, "only the numbers of the episodes change");
                    Answer { alternative: alternative.clone(), ..Answer::default() }
                }))
            };
            change(core, show, ask, &files, None, |_, _, before, answer| {
                let mut change = Change::new(before, answer);
                change.renumber(&numbers)?;
                Ok(change)
            })
        })
    }
}

/// Asks the source once and does with its answer what `work` says.
fn change<'a>(
    core: &Core,
    show: ShowId,
    ask: impl FnOnce() -> Result<Answer>,
    files: &Files,
    shown: Option<&EpisodeChanges>,
    work: impl for<'b> Fn(&Core, &Scope, &'b Series, &'b Answer) -> Result<Change<'b>> + 'a,
) -> Result<EpisodeChanges> {
    let item = ItemRef::Show(show);
    let answer = files.answer(ask)?;
    let changes = with_files(core, files, item, |core| {
        let before = Series::load(&core.store, show)?.ok_or(Error::NotFound)?;
        // The answer can be as old as the preview.
        let is_other = is_other_title(&before.show.metadata.ids, &answer.show.metadata.ids);
        if is_other || before.show.alternative != answer.alternative {
            return Err(Error::FilesChanged);
        }
        if before.show.locked.all {
            return Err(Error::Locked);
        }
        let scope = Scope::load(&core.store, before.show.library_id)?;
        let changes = work(core, &scope, &before, &answer)?.save(core, &scope, shown)?;
        core.events.send(AppEvent::ItemsChanged(scope.library.id));
        Ok(changes)
    });
    let changes = changes?.ok_or(Error::FilesChanged)?;
    if !files.is_preview() {
        // It would mix the orders.
        core.matches.forget(item);
    }
    Ok(changes)
}

/// What the sources know.
#[derive(Default)]
struct Answer {
    /// With the numbers of the new order.
    show: ScrapedShow,
    /// The alternative order the show had when they were asked.
    alternative: Option<AlternativeOrder>,
    /// The numbers of the episodes in that order. Empty when the source has it no more.
    former: Vec<Option<EpisodeNumber>>,
}

/// The show at its sources, with the numbers of the alternative order. Empty for a show without a match, and without any
/// source as long as nothing needs one.
fn ask(core: &Core, show: ShowId, alternative: Option<&AlternativeOrder>) -> Result<Answer> {
    let show = core.store.show(show)?.ok_or(Error::NotFound)?;
    let ids = &show.metadata.ids;
    let empty = Answer { alternative: show.alternative.clone(), ..Answer::default() };
    if ids.is_empty() && alternative.is_none() {
        return Ok(empty);
    }
    let sources = Sources::new(core, &Scope::load(&core.store, show.library_id)?, ItemRef::Show(show.id));
    let main = match sources.main() {
        Err(ProviderError::MissingKey) if alternative.is_none() && show.alternative.is_none() => return Ok(empty),
        main => main?,
    };
    core.jobs.runtime().block_on(async {
        let found = main.by_ids(ids, sources.locale()).await.map_err(|error| match error {
            ProviderError::UnsupportedId => Error::NoMatch,
            error => error.into(),
        })?;
        let Fetched::Show(mut found) = sources.complete(found, ids, false).await else { return Err(Error::NoMatch) };
        let numbers = |show: &ScrapedShow| show.episodes.iter().map(|known| known.numbers.alternative).collect();
        let mut former = Vec::new();
        if let Some(old) = show.alternative.as_ref().filter(|old| Some(*old) != alternative) {
            // Without these numbers, nobody knows which episodes the numbers of the user are. When the source has the
            // order no more, the ids have to do, or the show could never leave it.
            let mut in_old = found.clone();
            match sources.renumber(&mut in_old, old).await {
                Err(ProviderError::NotFound) => {}
                answer => {
                    answer?;
                    former = numbers(&in_old);
                }
            }
        }
        if let Some(order) = alternative {
            sources.renumber(&mut found, order).await?;
        }
        if show.alternative.as_ref() == alternative {
            former = numbers(&found);
        }
        Ok(Answer { show: *found, former, ..empty })
    })
}

struct Change<'a> {
    before: &'a Series,
    scraped: &'a ScrapedShow,
    /// See [`Answer::former`].
    former: &'a [Option<EpisodeNumber>],
    series: Series,
}

/// What a file becomes in another order.
struct Target {
    episode: EpisodeId,
    /// The number until now.
    old: Option<EpisodeNumber>,
    number: Option<EpisodeNumber>,
    /// Of the episode at the source.
    position: Option<usize>,
    claim: Claim,
}

/// Who gets an episode or a number that several files could have, the first one first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Claim {
    Locked,
    /// The file has the number in its name.
    Named,
    /// It stays the episode it is.
    Kept,
    /// The source does not know its number.
    Unknown,
}

impl<'a> Change<'a> {
    fn new(before: &'a Series, answer: &'a Answer) -> Self {
        Self { before, scraped: &answer.show, former: &answer.former, series: before.clone() }
    }

    /// The provider's data for an episode of the show as it was. The number says it, because the user can have changed it
    /// after the match; the id only when there is none or two have the same.
    fn position(&self, episode: &Episode) -> Option<usize> {
        let (found, order) = (&self.scraped.episodes, self.before.show.order);
        let ids = &episode.metadata.ids;
        let by_id = found.iter().position(|known| known.metadata.ids.iter().any(|id| ids.contains(id)));
        let number = self.before.number_of(episode);
        let is_alternative = order == EpisodeOrder::Alternative;
        let number_of = |position: usize| {
            if is_alternative { self.former.get(position).copied()? } else { found[position].numbers.in_order(order) }
        };
        if number.is_none() || is_alternative && self.former.is_empty() {
            return by_id.or_else(|| {
                // The numbers found can be those of another alternative order.
                let order = if is_alternative { EpisodeOrder::Aired } else { order };
                find_episode(episode, order, found)
            });
        }
        by_id.filter(|position| number_of(*position) == number).or_else(|| {
            if is_alternative {
                (0..found.len()).find(|position| number_of(*position) == number)
            } else {
                find_episode(episode, order, found)
            }
        })
    }

    /// What the files and the locked episodes become. None gets the episode or the number of another one, except for
    /// versions of the same one.
    fn targets(&self, choice: &OrderChoice, bad_words: &[String]) -> Vec<Target> {
        let (before, found, order) = (self.before, &self.scraped.episodes, choice.order);
        let files = || before.episodes.iter().filter(|episode| !episode.files.is_empty() || episode.locked.all);
        let named = files().filter_map(|episode| {
            let number = before.number_of(episode).filter(|_| !choice.keeps_episodes)?;
            is_in_name(before, episode, number, bad_words).then_some(number)
        });
        let named: HashSet<EpisodeNumber> = named.collect();
        let mut targets: Vec<Target> = files()
            .map(|episode| {
                let (old, current) = (before.number_of(episode), self.position(episode));
                let by_name = old
                    .filter(|old| named.contains(old))
                    .and_then(|old| found.iter().position(|known| known.numbers.in_order(order) == Some(old)));
                let (claim, position, number) = match (by_name, current) {
                    _ if episode.locked.all => (Claim::Locked, current, old),
                    (Some(position), _) => (Claim::Named, Some(position), old),
                    (None, Some(position)) => (Claim::Kept, current, found[position].numbers.in_order(order)),
                    // Nobody knows more about it than its number.
                    (None, None) => (Claim::Unknown, None, episode.numbers.in_order(order).or(old)),
                };
                Target { episode: episode.id, old, number, position, claim }
            })
            .collect();
        targets.sort_by_key(|target| target.claim);
        let mut positions: HashMap<usize, Option<EpisodeNumber>> = HashMap::new();
        let mut numbers: HashMap<EpisodeNumber, Option<EpisodeNumber>> = HashMap::new();
        for target in &mut targets {
            let is_free = |owner: Option<&Option<EpisodeNumber>>| {
                owner.is_none_or(|owner| owner.is_some() && *owner == target.old)
            };
            let has_place = is_free(target.position.and_then(|position| positions.get(&position)))
                && is_free(target.number.and_then(|number| numbers.get(&number)));
            if target.claim != Claim::Locked && !has_place {
                let episode = files().find(|episode| episode.id == target.episode);
                (target.number, target.position) = (None, episode.and_then(|episode| self.position(episode)));
                continue;
            }
            target.position.map(|position| positions.entry(position).or_insert(target.old));
            target.number.map(|number| numbers.entry(number).or_insert(target.old));
        }
        targets
    }

    fn reorder(&mut self, choice: &OrderChoice, bad_words: &[String], unwanted: &HashSet<EpisodeId>) {
        let (before, found, order) = (self.before, &self.scraped.episodes, choice.order);
        let positions: HashMap<EpisodeId, usize> =
            before.episodes.iter().filter_map(|episode| Some((episode.id, self.position(episode)?))).collect();
        let targets = self.targets(choice, bad_words);
        let targets: HashMap<EpisodeId, Target> = targets.into_iter().map(|target| (target.episode, target)).collect();
        // The first file of each episode.
        let mut used: BTreeMap<usize, EpisodeId> = BTreeMap::new();
        for episode in &mut self.series.episodes {
            let Some(target) = targets.get(&episode.id) else { continue };
            if let Some(position) = target.position.filter(|_| target.number.is_some()) {
                used.entry(position).or_insert(episode.id);
            }
            if target.claim == Claim::Locked {
                keep_number(episode, order, target.number);
                continue;
            }
            let new = target.position.map(|position| &found[position]);
            // The number can say something else than the texts.
            let is_other = target.position != positions.get(&episode.id).copied()
                || new.is_some_and(|new| is_other_title(&episode.metadata.ids, &new.metadata.ids));
            become_episode(episode, order, target.number, new, is_other);
            if target.number.is_none() {
                keep_number(episode, order, None);
            }
        }
        for target in targets.values() {
            // Nobody else is it, so nobody misses it.
            target.position.map(|position| used.entry(position).or_insert(target.episode));
        }

        // A locked episode can have the number of one that no file is.
        let taken: HashSet<EpisodeNumber> = targets.values().filter_map(|target| target.number).collect();

        let mut users: Vec<(EpisodeId, UserState)> = Vec::new();
        self.series.episodes.retain_mut(|episode| {
            if targets.contains_key(&episode.id) {
                return true;
            }
            let position = positions.get(&episode.id).copied();
            if let Some(owner) = position.and_then(|position| used.get(&position)) {
                users.push((*owner, episode.user.clone()));
                return false;
            }
            used.extend(position.map(|position| (position, episode.id)));
            let known = position.map(|position| &found[position]);
            become_episode(episode, order, known.and_then(|known| known.numbers.in_order(order)), known, false);
            if episode.numbers.in_order(order).is_some_and(|number| taken.contains(&number)) {
                keep_number(episode, order, None);
            }
            let is_touched = episode.locked != LockedFields::default() || episode.user != UserState::default();
            episode.numbers.in_order(order).is_some() || is_touched || unwanted.contains(&episode.id)
        });
        self.give_users(users);
        let is_taken =
            |known: &ScrapedEpisode| known.numbers.in_order(order).is_some_and(|number| taken.contains(&number));
        let hidden = (0..found.len()).filter(|position| is_taken(&found[*position]));
        add_missing(&mut self.series, self.scraped, &used.into_keys().chain(hidden).collect());

        let is_other = before.show.alternative != choice.alternative;
        if is_other {
            for season in &mut self.series.seasons {
                season.metadata.forget(&season.locked);
            }
        }
        add_seasons(&mut self.series);
        self.name_seasons(|_| is_other);
        if is_other {
            // Nothing would be left in them.
            let numbers: HashSet<u32> = self.seasons_in_use().collect();
            self.series.seasons.retain(|season| {
                !season.files.is_empty() || season.locked != LockedFields::default() || numbers.contains(&season.number)
            });
        }
    }

    fn renumber(&mut self, files: &[(EpisodeId, Vec<EpisodeNumber>)]) -> Result<()> {
        let (before, found, order) = (self.before, &self.scraped.episodes, self.before.show.order);
        let mut groups = before.groups();
        let mut changes = Vec::new();
        for (id, numbers) in files {
            let is_picked = |group: &Vec<usize>| group.iter().any(|index| before.episodes[*index].id == *id);
            let group = groups.iter().position(is_picked).ok_or(Error::NotFound)?;
            let numbers: BTreeSet<EpisodeNumber> = numbers.iter().copied().collect();
            if numbers.is_empty() {
                return Err(Error::NotFound);
            }
            changes.push((groups.swap_remove(group), numbers));
        }
        // What is left are the other files.
        let mut taken: HashSet<EpisodeNumber> =
            groups.iter().flatten().filter_map(|index| before.number_of(&before.episodes[*index])).collect();
        if let Some(number) = changes.iter().flat_map(|(_, numbers)| numbers).find(|number| !taken.insert(**number)) {
            return Err(Error::NumberTaken(*number));
        }

        let mut left = BTreeSet::new();
        for (group, mut numbers) in changes {
            left.extend(group.iter().filter_map(|index| self.position(&before.episodes[*index])));
            let (mut same, mut others) = (Vec::new(), Vec::new());
            for index in group {
                let episode = &before.episodes[index];
                let is_same = before.number_of(episode).is_some_and(|number| numbers.remove(&number));
                if is_same { &mut same } else { &mut others }.push(episode);
            }
            // It would get another number or go.
            if let Some(locked) = others.iter().find(|episode| episode.locked.all) {
                return Err(self.is_locked(locked));
            }
            let first = *same.first().or(others.first()).ok_or(Error::NotFound)?;
            let mut others = others.into_iter();
            for number in numbers {
                let old = others.next();
                let known = found.iter().position(|known| known.numbers.in_order(order) == Some(number));
                self.fill(first, old.map(|old| old.id), number, known)?;
            }
            let mut users = Vec::new();
            for gone in others {
                self.series.episodes.retain(|episode| episode.id != gone.id);
                users.push((first.id, gone.user.clone()));
            }
            self.give_users(users);
        }

        let now: BTreeSet<usize> = self.series.episodes.iter().filter_map(|episode| self.position(episode)).collect();
        // Only what the files left behind; a scrape lists the rest.
        let used = (0..found.len()).filter(|position| now.contains(position) || !left.contains(position)).collect();
        add_missing(&mut self.series, self.scraped, &used);
        let known: HashSet<SeasonId> = before.seasons.iter().map(|season| season.id).collect();
        add_seasons(&mut self.series);
        self.name_seasons(|id| !known.contains(&id));
        Ok(())
    }

    /// Makes `old`, or a new episode in the file of `first`, the one with this number. A missing one with the number has a
    /// file now.
    fn fill(
        &mut self,
        first: &Episode,
        old: Option<EpisodeId>,
        number: EpisodeNumber,
        known: Option<usize>,
    ) -> Result<()> {
        let (before, found) = (self.before, known.map(|position| &self.scraped.episodes[position]));
        let order = before.show.order;
        let is_missing = |episode: &Episode| episode.files.is_empty() && before.number_of(episode) == Some(number);
        let missing = self.series.episodes.iter().position(is_missing);
        let missing = missing.map(|position| self.series.episodes.swap_remove(position));
        if let Some(locked) = missing.as_ref().filter(|missing| missing.locked.all) {
            return Err(self.is_locked(locked));
        }
        if old.is_none() {
            self.series.episodes.push(Episode {
                id: EpisodeId::NEW,
                numbers: EpisodeNumbers::default(),
                metadata: mm_domain::tv::EpisodeMetadata::default(),
                locked: LockedFields::default(),
                user: UserState { rating: None, note: None, ..first.user.clone() },
                ..first.clone()
            });
        }
        let is_wanted = |episode: &&mut Episode| old.is_none_or(|id| episode.id == id);
        let Some(episode) = self.series.episodes.iter_mut().rfind(is_wanted) else { return Ok(()) };
        // Without an answer, the texts wait for the next match.
        let is_asked = !self.scraped.episodes.is_empty();
        let is_other = found.is_some() || missing.is_some() || is_asked && !episode.metadata.ids.is_empty();
        episode.numbers = EpisodeNumbers::default();
        become_episode(episode, order, Some(number), found, is_other);
        if let Some(missing) = missing {
            if found.is_none() {
                episode.metadata.merge(missing.metadata, &episode.locked);
            }
            merge_user(&mut episode.user, missing.user);
        }
        Ok(())
    }

    fn is_locked(&self, episode: &Episode) -> Error {
        Error::EpisodeLocked(NumberedTitle {
            number: self.before.number_of(episode),
            title: episode.metadata.title.clone(),
        })
    }

    fn give_users(&mut self, users: Vec<(EpisodeId, UserState)>) {
        for (id, user) in users {
            if let Some(episode) = self.series.episodes.iter_mut().find(|episode| episode.id == id) {
                merge_user(&mut episode.user, user);
            }
        }
    }

    fn name_seasons(&mut self, is_picked: impl Fn(SeasonId) -> bool) {
        for season in self.series.seasons.iter_mut().filter(|season| is_picked(season.id)) {
            if let Some(found) = self.scraped.seasons.iter().find(|found| found.number == season.number) {
                season.metadata.merge(found.metadata.clone(), &season.locked);
            }
        }
    }

    fn seasons_in_use(&self) -> impl Iterator<Item = u32> {
        let numbers = self.series.episodes.iter().filter_map(|episode| self.series.number_of(episode));
        numbers.map(|number| number.season)
    }

    /// Changes nothing when that is not what the user was `shown`.
    fn save(self, core: &Core, scope: &Scope, shown: Option<&EpisodeChanges>) -> Result<EpisodeChanges> {
        let (before, series) = (self.before, self.series);
        let (old, mut new) = (by_video(before), by_video(&series));
        let videos = old.len();
        let mut files: Vec<FileEpisodes> = old
            .into_iter()
            .map(|(video, before)| FileEpisodes {
                video: video.to_owned(),
                before,
                after: new.remove(video).unwrap_or_default(),
            })
            .filter(|file| file.before != file.after)
            .collect();
        files.sort_by(|a, b| (&a.after, &a.video).cmp(&(&b.after, &b.video)));
        let unchanged = videos - files.len();
        let is_reordered =
            (before.show.order, &before.show.alternative) != (series.show.order, &series.show.alternative);
        let has_images =
            |files: &[mm_domain::files::MediaFile]| files.iter().any(|file| matches!(file.role, FileRole::Artwork(_)));
        let with_images = series.seasons.iter().filter(|season| is_reordered && has_images(&season.files));
        let seasons_with_images = with_images.map(|season| season.number).collect();
        let is_locked = |group: &Vec<usize>| group.iter().any(|index| before.episodes[*index].locked.all);
        let locked = before.groups().iter().filter(|group| is_reordered && is_locked(group)).count();
        let changes = EpisodeChanges { files, unchanged, locked, seasons_with_images, problems: Vec::new() };
        if shown.is_some_and(|shown| changes != EpisodeChanges { problems: Vec::new(), ..shown.clone() }) {
            return Err(Error::FilesChanged);
        }

        let episodes: HashSet<EpisodeId> = series.episodes.iter().map(|episode| episode.id).collect();
        let seasons: HashSet<SeasonId> = series.seasons.iter().map(|season| season.id).collect();
        let episodes = before.episodes.iter().map(|old| old.id).filter(|id| !episodes.contains(id));
        let seasons = before.seasons.iter().map(|old| old.id).filter(|id| !seasons.contains(id));
        let gone: Vec<ItemRef> = episodes.map(ItemRef::Episode).chain(seasons.map(ItemRef::Season)).collect();
        core.store.remove_items(&gone)?;
        let problems = series.save(core, scope, Some(before), NfoMode::Auto, &Picked::default())?;
        Ok(EpisodeChanges { problems, ..changes })
    }
}

/// Changes nothing but which order the number is in. `None` takes away also what would stand in for it.
fn keep_number(episode: &mut Episode, order: EpisodeOrder, number: Option<EpisodeNumber>) {
    match number {
        None if order == EpisodeOrder::Alternative => episode.numbers.alternative = None,
        None => episode.numbers = EpisodeNumbers::default(),
        Some(number) if episode.numbers.in_order(order) != Some(number) => episode.numbers.set(order, number),
        Some(_) => {}
    }
}

/// Whether the name of a file says that it is this episode. A number from the user or an NFO file says more than it.
fn is_in_name(series: &Series, episode: &Episode, number: EpisodeNumber, bad_words: &[String]) -> bool {
    let show = &series.show.folder;
    let folder = show.file_name().unwrap_or_default().to_string_lossy();
    episode.files.iter().filter(|file| file.role == FileRole::Video).any(|video| {
        let path = video.path.strip_prefix(show).unwrap_or(&video.path);
        let parsed = mm_parser::parse_episode(&folder, &path.to_string_lossy(), bad_words);
        parsed.season.unwrap_or(1) == number.season && parsed.episodes.contains(&number.episode)
    })
}

/// `is_other`: it was another episode until now, so what is known of that one goes, except for locked fields.
fn become_episode(
    episode: &mut Episode,
    order: EpisodeOrder,
    number: Option<EpisodeNumber>,
    found: Option<&ScrapedEpisode>,
    is_other: bool,
) {
    let old = episode.numbers;
    if is_other || found.is_some() {
        episode.numbers = found.map_or_default(|found| found.numbers);
    }
    if !is_other {
        let numbers = &mut episode.numbers;
        numbers.aired = numbers.aired.or(old.aired);
        numbers.dvd = numbers.dvd.or(old.dvd);
        numbers.absolute = numbers.absolute.or(old.absolute);
        numbers.display = numbers.display.or(old.display);
    }
    if order != EpisodeOrder::Alternative {
        episode.numbers.alternative = None;
    }
    if let Some(number) = number.filter(|number| episode.numbers.in_order(order) != Some(*number)) {
        episode.numbers.set(order, number);
    }
    if is_other {
        episode.metadata.forget(&episode.locked);
        if let Some(found) = found {
            episode.metadata.merge(found.metadata.clone(), &episode.locked);
        }
    }
}

fn by_video(series: &Series) -> HashMap<&Path, Vec<NumberedTitle>> {
    let mut videos: HashMap<&Path, Vec<NumberedTitle>> = HashMap::new();
    for episode in &series.episodes {
        for file in episode.files.iter().filter(|file| file.role == FileRole::Video) {
            let title = NumberedTitle { number: series.number_of(episode), title: episode.metadata.title.clone() };
            videos.entry(&file.path).or_default().push(title);
        }
    }
    for episodes in videos.values_mut() {
        episodes.sort();
    }
    videos
}
