//! What was watched at a media server, found by ids and never by a title alone. In doubt a title is not found: a wrong
//! mark cannot be told from a right one later.
//!
//! - A movie by any id both sides know, unless another service has different ids for the two.
//! - An episode by its own ids, in the same way. Without a hit in a show, by an id of the show with season and episode
//!   number, if the number means the same episode as it was aired and as the show is ordered here: nobody knows which
//!   of the two the file names at the server follow.
//! - Every copy of a title in the library counts.

use std::collections::{HashMap, HashSet};

use mm_domain::ids::ItemRef;
use mm_domain::metadata::ExternalId;
use mm_domain::rows::{UserData, UserDataChange};
use mm_domain::tv::EpisodeNumber;
use mm_providers::{Play, PlayedEpisode, Watched};

use super::SyncPlan;

/// Something the other side knows that no title here is certain to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotFound {
    /// "Heat (1995)" or "Dark S01E02", as the server calls it.
    pub title: String,
    pub why: WhyNotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyNotFound {
    /// It is not in the library, or one side has no ids for it.
    Missing,
    /// There is a title that could be it, but a service has another id for that one.
    OtherIds,
    /// There is an episode with this number, but it may be another one.
    UnsureNumber,
}

/// Positions in the list of our items.
type Found = HashSet<usize>;

struct Ours<'a> {
    all: &'a [UserData],
    /// The ids of the episodes themselves, by position.
    own: Vec<Vec<&'a ExternalId>>,
    movies: HashMap<&'a ExternalId, Vec<usize>>,
    episodes: HashMap<&'a ExternalId, Vec<usize>>,
    /// By an id of the show and either number.
    numbers: HashMap<(&'a ExternalId, EpisodeNumber), Vec<usize>>,
}

impl<'a> Ours<'a> {
    fn new(all: &'a [UserData]) -> Self {
        let mut ours =
            Self { all, own: own_ids(all), movies: HashMap::new(), episodes: HashMap::new(), numbers: HashMap::new() };
        for (position, data) in all.iter().enumerate() {
            match data.item {
                ItemRef::Movie(_) => {
                    data.ids.iter().for_each(|id| ours.movies.entry(id).or_default().push(position));
                }
                ItemRef::Episode(_) => {
                    ours.own[position].iter().for_each(|id| ours.episodes.entry(id).or_default().push(position));
                    let aired = data.number.filter(|number| Some(*number) != data.shown_number);
                    for number in data.shown_number.into_iter().chain(aired) {
                        data.ids.iter().for_each(|id| ours.numbers.entry((id, number)).or_default().push(position));
                    }
                }
                _ => {}
            }
        }
        ours
    }

    fn find_movie(&self, play: &Play) -> Result<Found, WhyNotFound> {
        let candidates = play.ids.iter().filter_map(|id| self.movies.get(id)).flatten().copied();
        certain(candidates, |position| {
            if contradict(&self.all[position].ids.iter(), &play.ids.iter()) {
                Err(WhyNotFound::OtherIds)
            } else {
                Ok(())
            }
        })
    }

    fn find_episode(&self, play: &Play, episode: &PlayedEpisode) -> Result<Found, WhyNotFound> {
        let theirs = own_ids_there(play, episode);
        let candidates = theirs.iter().filter_map(|id| self.episodes.get(id)).flatten().copied();
        let by_id = certain(candidates, |position| self.same_ids(position, &theirs));
        let hits = by_id.clone().unwrap_or_default();
        let shows: HashSet<_> = hits.iter().map(|position| self.all[*position].show).collect();
        let candidates = episode.number.into_iter().flat_map(|number| self.at(play, number));
        let by_number = certain(candidates.filter(|position| !shows.contains(&self.all[*position].show)), |position| {
            self.same_ids(position, &theirs)?;
            self.same_number(position, play, episode.number, !theirs.is_empty())
        });
        match (by_id, by_number) {
            (Ok(by_id), Ok(by_number)) => Ok(by_id.into_iter().chain(by_number).collect()),
            (Ok(found), Err(_)) | (Err(_), Ok(found)) => Ok(found),
            (Err(WhyNotFound::Missing), Err(why)) | (Err(why), Err(_)) => Err(why),
        }
    }

    /// The episode `number` of a file whose first one is `episode`, found as `firsts`. The server knows its number only.
    fn find_further(
        &self,
        play: &Play,
        episode: &PlayedEpisode,
        firsts: &Found,
        number: EpisodeNumber,
    ) -> Result<Found, WhyNotFound> {
        let Some(first) = episode.number else { return Err(WhyNotFound::Missing) };
        let has_ids = !own_ids_there(play, episode).is_empty();
        certain(self.at(play, number), |position| {
            self.same_number(position, play, Some(number), has_ids)?;
            let data = &self.all[position];
            let of_show = |other: &usize| self.all[*other].show == data.show;
            let at_first: Found = self.at(play, first).filter(of_show).collect();
            // Or the two sides number this show differently.
            let is_same = at_first == firsts.iter().copied().filter(of_show).collect();
            let is_next = number.episode == first.episode + 1 && episode.last == Some(number.episode);
            let in_one_file = || at_first.iter().any(|other| shares_video(&self.all[*other], data));
            if is_same && (is_next || in_one_file()) { Ok(()) } else { Err(WhyNotFound::UnsureNumber) }
        })
    }

    /// What has this number here, as it was aired or as it is shown.
    fn at<'b>(&'b self, play: &'b Play, number: EpisodeNumber) -> impl Iterator<Item = usize> + 'b {
        play.ids.iter().filter_map(move |id| self.numbers.get(&(id, number))).flatten().copied()
    }

    fn same_ids(&self, position: usize, theirs: &[&ExternalId]) -> Result<(), WhyNotFound> {
        if contradict(&self.own[position].iter().copied(), &theirs.iter().copied()) {
            return Err(WhyNotFound::OtherIds);
        }
        Ok(())
    }

    fn same_number(
        &self,
        position: usize,
        play: &Play,
        number: Option<EpisodeNumber>,
        has_ids_there: bool,
    ) -> Result<(), WhyNotFound> {
        let data = &self.all[position];
        if contradict(&data.ids.iter(), &play.ids.iter()) {
            return Err(WhyNotFound::OtherIds);
        }
        let is_moved = |other: &UserData| other.number != other.shown_number;
        let mut others = number.into_iter().flat_map(|number| self.at(play, number)).map(|other| &self.all[other]);
        // Each service has its own order of the specials, and no hit by ids says that they are of different ones.
        let is_special = number.is_some_and(|number| number.season == 0);
        let is_other_special = is_special && has_ids_there && !self.own[position].is_empty();
        if is_other_special || others.any(|other| other.show == data.show && is_moved(other)) {
            return Err(WhyNotFound::UnsureNumber);
        }
        Ok(())
    }
}

/// An NFO file can hold the id of the show in place of the one of the episode. It is an id of the show, or several
/// episodes of the show have it.
fn own_ids(all: &[UserData]) -> Vec<Vec<&ExternalId>> {
    let mut holders: HashMap<_, usize> = HashMap::new();
    for data in all {
        data.episode_ids.iter().for_each(|id| *holders.entry((data.show, id)).or_default() += 1);
    }
    let is_own = |data: &UserData, id: &&ExternalId| !data.ids.contains(id) && holders[&(data.show, *id)] == 1;
    all.iter().map(|data| data.episode_ids.iter().filter(|id| is_own(data, id)).collect()).collect()
}

fn own_ids_there<'a>(play: &Play, episode: &'a PlayedEpisode) -> Vec<&'a ExternalId> {
    episode.ids.iter().filter(|id| !play.ids.contains(id)).collect()
}

/// Those that `check` lets through, or why there are none.
fn certain(
    candidates: impl Iterator<Item = usize>,
    check: impl Fn(usize) -> Result<(), WhyNotFound>,
) -> Result<Found, WhyNotFound> {
    let mut why = WhyNotFound::Missing;
    let mut found = Found::new();
    for position in candidates {
        match check(position) {
            Ok(()) => drop(found.insert(position)),
            Err(doubt) => why = doubt,
        }
    }
    if found.is_empty() { Err(why) } else { Ok(found) }
}

/// Whether a service both sides know has no id in common for them.
pub fn contradict<'a>(
    ours: &(impl Iterator<Item = &'a ExternalId> + Clone),
    theirs: &(impl Iterator<Item = &'a ExternalId> + Clone),
) -> bool {
    theirs.clone().any(|id| {
        let mut at_service = ours.clone().filter(|ours| ours.provider == id.provider).peekable();
        at_service.peek().is_some() && !at_service.any(|ours| theirs.clone().any(|theirs| theirs == ours))
    })
}

fn shares_video(one: &UserData, other: &UserData) -> bool {
    one.videos.iter().any(|video| other.videos.contains(video))
}

/// What would become watched here, and what the library does not have.
pub fn compare_plays(all: &[UserData], plays: &[Play]) -> SyncPlan {
    let ours = Ours::new(all);
    let mut seen: Vec<Option<Watched>> = vec![None; all.len()];
    let mut plan = SyncPlan::default();
    let mut take = |play: &Play, number: Option<EpisodeNumber>, found: Result<Found, WhyNotFound>| match found {
        Ok(found) => {
            for position in found {
                let known = seen[position].get_or_insert(play.watched);
                known.plays = known.plays.max(play.watched.plays);
                known.last = known.last.max(play.watched.last);
            }
        }
        Err(why) => plan.not_found.push(NotFound { title: name_of(play, number), why }),
    };
    for play in plays {
        let Some(episode) = &play.episode else {
            take(play, None, ours.find_movie(play));
            continue;
        };
        let firsts = ours.find_episode(play, episode);
        if let (Some(first), Some(last)) = (episode.number, episode.last) {
            let known = firsts.clone().unwrap_or_default();
            for number in (first.episode..=last).skip(1).map(|episode| EpisodeNumber { episode, ..first }) {
                take(play, Some(number), ours.find_further(play, episode, &known, number));
            }
        }
        take(play, episode.number, firsts);
    }
    for (data, seen) in all.iter().zip(seen) {
        let Some(Watched { plays, last }) = seen.filter(|_| !data.watched) else { continue };
        plan.here.push(UserDataChange { item: data.item, watched: Some((plays, last)), rating: None });
        if !plan.libraries.contains(&data.library) {
            plan.libraries.push(data.library);
        }
    }
    plan.not_found.sort_by_cached_key(|missing| missing.title.to_lowercase());
    plan
}

fn name_of(play: &Play, number: Option<EpisodeNumber>) -> String {
    match number {
        Some(EpisodeNumber { season, episode }) => format!("{} S{season:02}E{episode:02}", play.title),
        None => play.title.clone(),
    }
}

#[cfg(test)]
#[path = "plays_tests.rs"]
mod tests;
