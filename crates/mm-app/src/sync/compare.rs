//! Who knows what the other does not.
//!
//! - Watched wins: what one side has watched becomes watched on the other, never the other way round.
//! - The newer rating wins. When nobody knows which one that is, both sides keep theirs. A rating that was taken away
//!   here stays away here, and stays at Trakt.
//! - A title with an id in common is still another one if a service has different ids for the two. Nothing is taken over
//!   from it, and nothing goes there either: the other side could take it for the one it knows.
//! - What has a video here is added to the collection. From Trakt, the collection says nothing: the app shows files.

use std::collections::{BTreeSet, HashMap, HashSet};

use mm_domain::ids::{ItemRef, LibraryId, Timestamp};
use mm_domain::metadata::ExternalId;
use mm_domain::rows::{RatingChange, UserData, UserDataChange};
use mm_domain::servers::SyncDirection;
use mm_providers::{Entry, EntryKind, Rated, Trakt, Watched};

use super::plays::{NotFound, WhyNotFound, contradict};

/// Everything the other side knows.
#[derive(Default)]
pub struct Theirs {
    pub watched: Vec<Entry<Watched>>,
    pub ratings: Vec<Entry<Rated>>,
    pub collection: Vec<Entry<()>>,
}

/// What a sync would do.
#[derive(Debug, Clone, Default)]
pub struct SyncPlan {
    pub(super) here: Vec<UserDataChange>,
    pub(super) libraries: Vec<LibraryId>,
    pub(super) plays: Vec<Entry<Watched>>,
    pub(super) ratings: Vec<Entry<Rated>>,
    pub(super) owned: Vec<Entry<Timestamp>>,
    pub(super) replaced_there: usize,
    pub(super) differing: usize,
    /// Known there, but not found in the library for certain.
    pub(super) not_found: Vec<NotFound>,
    /// How many syncs there were before the comparison.
    pub(super) syncs: u64,
}

/// How much a sync would change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SyncCounts {
    pub watched_here: usize,
    /// Where there was no rating.
    pub rated_here: usize,
    pub replaced_here: usize,
    pub watched_there: usize,
    pub rated_there: usize,
    pub replaced_there: usize,
    pub collected_there: usize,
    /// Ratings that are not the same and stay, because nobody knows which one is newer.
    pub differing: usize,
}

impl SyncPlan {
    #[must_use]
    pub fn counts(&self) -> SyncCounts {
        let ratings = || self.here.iter().filter_map(|change| change.rating);
        SyncCounts {
            watched_here: self.here.iter().filter(|change| change.watched.is_some()).count(),
            rated_here: ratings().filter(|rating| rating.from.is_none()).count(),
            replaced_here: ratings().filter(|rating| rating.from.is_some()).count(),
            watched_there: self.plays.len(),
            rated_there: self.ratings.len() - self.replaced_there,
            replaced_there: self.replaced_there,
            collected_there: self.owned.len(),
            differing: self.differing,
        }
    }

    /// What the other side knows and was not found here for certain. Of Kodi and Trakt only what is here with other ids.
    #[must_use]
    pub fn not_found(&self) -> &[NotFound] {
        &self.not_found
    }

    /// Whether nothing would change.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.here.is_empty() && self.plays.is_empty() && self.ratings.is_empty() && self.owned.is_empty()
    }
}

type Key<'a> = (EntryKind, &'a ExternalId);

struct Index<'a, T>(HashMap<Key<'a>, Vec<&'a Entry<T>>>);

impl<'a, T> Index<'a, T> {
    fn new(entries: &'a [Entry<T>]) -> Self {
        let mut index: HashMap<_, Vec<_>> = HashMap::new();
        for entry in entries {
            entry.ids.iter().for_each(|id| index.entry((entry.kind, id)).or_default().push(entry));
        }
        Self(index)
    }

    fn find(&self, data: &UserData, kind: EntryKind) -> Option<&'a T> {
        let mut candidates = data.ids.iter().filter_map(|id| self.0.get(&(kind, id))).flatten();
        let same = candidates.find(|entry| !contradict(&data.ids.iter(), &entry.ids.iter()));
        same.map(|entry| &entry.value)
    }
}

/// The ids of all movies and shows there. An episode stands for its show, whatever its number.
#[derive(Default)]
struct Titles<'a>(HashMap<(bool, &'a ExternalId), HashSet<&'a [ExternalId]>>);

impl<'a> Titles<'a> {
    fn add<T>(&mut self, entries: &'a [Entry<T>]) {
        for Entry { ids, kind, .. } in entries {
            let is_movie = *kind == EntryKind::Movie;
            for id in ids {
                self.0.entry((is_movie, id)).or_default().insert(ids);
            }
        }
    }

    /// Whether there are only others that share an id with it.
    fn has_only_others(&self, data: &UserData, kind: EntryKind) -> bool {
        let is_movie = kind == EntryKind::Movie;
        let mut candidates = data.ids.iter().filter_map(|id| self.0.get(&(is_movie, id))).flatten().peekable();
        candidates.peek().is_some() && candidates.all(|ids| contradict(&data.ids.iter(), &ids.iter()))
    }
}

/// What goes to Trakt. A title that is in several libraries goes there once, or it would count as watched twice.
struct Outgoing<'a, T> {
    entries: Vec<Entry<T>>,
    seen: HashSet<Key<'a>>,
}

impl<'a, T> Outgoing<'a, T> {
    fn new() -> Self {
        Self { entries: Vec::new(), seen: HashSet::new() }
    }

    /// Whether it goes there.
    fn add(&mut self, data: &'a UserData, kind: EntryKind, value: T) -> bool {
        let is_new = !data.ids.iter().any(|id| self.seen.contains(&(kind, id)));
        self.seen.extend(data.ids.iter().map(|id| (kind, id)));
        let goes = is_new && Trakt::can_find(&data.ids, kind);
        if goes {
            self.entries.push(Entry { ids: data.ids.clone(), kind, value });
        }
        goes
    }
}

pub fn compare(ours: &[UserData], theirs: &Theirs, direction: SyncDirection) -> SyncPlan {
    let (watched, ratings) = (Index::new(&theirs.watched), Index::new(&theirs.ratings));
    let collection = Index::new(&theirs.collection);
    let mut titles = Titles::default();
    titles.add(&theirs.watched);
    titles.add(&theirs.ratings);
    titles.add(&theirs.collection);
    let (mut plays, mut rated, mut owned) = (Outgoing::new(), Outgoing::new(), Outgoing::new());
    let mut plan = SyncPlan::default();
    // Each show once, not all its episodes.
    let mut others = BTreeSet::new();
    for data in ours {
        let Some(kind) = kind_of(data) else { continue };
        if titles.has_only_others(data, kind) {
            others.insert(&data.title);
            continue;
        }
        let mut change = UserDataChange { item: data.item, watched: None, rating: None };
        match watched.find(data, kind) {
            Some(seen) if !data.watched && direction.changes_app() => change.watched = Some((seen.plays, seen.last)),
            None if data.watched && direction.changes_trakt() => {
                plays.add(data, kind, Watched { plays: 1, last: data.last_played });
            }
            _ => {}
        }
        let rating_there = ratings.find(data, kind);
        match newer_rating(data, rating_there) {
            Newer::Theirs(to) if direction.changes_app() => {
                change.rating = Some(RatingChange { to, from: data.rating, rated: data.rated });
            }
            Newer::Ours(rating) if direction.changes_trakt() => {
                let is_sent = rated.add(data, kind, Rated { rating, at: data.rated });
                plan.replaced_there += usize::from(is_sent && rating_there.is_some());
            }
            Newer::Unknown => plan.differing += 1,
            _ => {}
        }
        if data.has_video && direction.changes_trakt() && collection.find(data, kind).is_none() {
            owned.add(data, kind, data.added);
        }
        if change.watched.is_some() || change.rating.is_some() {
            if !plan.libraries.contains(&data.library) {
                plan.libraries.push(data.library);
            }
            plan.here.push(change);
        }
    }
    let other = |title: &String| NotFound { title: title.clone(), why: WhyNotFound::OtherIds };
    plan.not_found = others.into_iter().map(other).collect();
    (plan.plays, plan.ratings, plan.owned) = (plays.entries, rated.entries, owned.entries);
    plan
}

/// `None` for an episode without a number.
fn kind_of(data: &UserData) -> Option<EntryKind> {
    match data.item {
        ItemRef::Movie(_) => Some(EntryKind::Movie),
        ItemRef::Show(_) => Some(EntryKind::Show),
        ItemRef::Episode(_) => data.number.map(EntryKind::Episode),
        _ => None,
    }
}

enum Newer {
    Ours(u8),
    Theirs(u8),
    /// Two ratings, and nobody knows which one came first.
    Unknown,
    /// Both say the same, or nothing has to be done.
    Neither,
}

fn newer_rating(data: &UserData, theirs: Option<&Rated>) -> Newer {
    let ours = data.rating.and_then(whole_stars);
    match (ours, theirs) {
        (None, None) => Newer::Neither,
        (Some(ours), None) => Newer::Ours(ours),
        (Some(ours), Some(theirs)) if ours == theirs.rating => Newer::Neither,
        (Some(ours), Some(theirs)) => match (data.rated, theirs.at) {
            (Some(here), Some(there)) if here > there => Newer::Ours(ours),
            (Some(_), Some(_)) => Newer::Theirs(theirs.rating),
            _ => Newer::Unknown,
        },
        // Taken away here, or never given.
        (None, Some(theirs)) if data.rated.is_some_and(|here| theirs.at.is_some_and(|there| here > there)) => {
            Newer::Neither
        }
        (None, Some(theirs)) => Newer::Theirs(theirs.rating),
    }
}

/// Trakt has no halves and no zero.
fn whole_stars(rating: f32) -> Option<u8> {
    let stars = (1..=10_u8).min_by(|a, b| (f32::from(*a) - rating).abs().total_cmp(&(f32::from(*b) - rating).abs()));
    stars.filter(|_| rating > 0.)
}

#[cfg(test)]
#[path = "compare_tests.rs"]
mod tests;
