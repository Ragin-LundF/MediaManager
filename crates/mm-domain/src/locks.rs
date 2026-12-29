//! Locked fields and the rule that merges scraped data into what is already there.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::metadata::{ExternalId, Provider, Rating};

/// Fields the user can protect. Not every item has every field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockableField {
    Title,
    OriginalTitle,
    SortTitle,
    Tagline,
    /// Plot and outline.
    Plot,
    /// Year, release date, air date and end date.
    ReleaseDate,
    Runtime,
    Certification,
    Status,
    Genres,
    Tags,
    Studios,
    Countries,
    Languages,
    /// Ratings and the place in the IMDb top 250.
    Ratings,
    ExternalIds,
    Cast,
    Crew,
    Trailers,
    MovieSet,
    /// Images on disk; checked by whoever downloads artwork, not by a metadata merge.
    Artwork,
}

/// The merge rule: a locked field stays, and a provider without a value never erases an existing one, unless the item
/// turns out to be another title.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LockedFields {
    /// Locks the item as a whole, whatever `fields` says.
    pub all: bool,
    pub fields: BTreeSet<LockableField>,
}

impl LockedFields {
    #[must_use]
    pub fn contains(&self, field: LockableField) -> bool {
        self.all || self.fields.contains(&field)
    }

    /// Starts taking over scraped data. `current` and `incoming` are the ids of the item before and after.
    ///
    /// Another id at the same provider means the old match was wrong: its data must go, not only be filled up. Locked
    /// ids say that the match is right.
    pub(crate) fn merging(&self, current: &[ExternalId], incoming: &[ExternalId]) -> Merge<'_> {
        let is_other = |new: &ExternalId| current.iter().any(|id| id.provider == new.provider && id.value != new.value);
        self.merging_other(incoming.iter().any(is_other))
    }

    /// Like [`Self::merging`], for whoever knows better than the ids alone whether it `is_other`.
    pub(crate) fn merging_other(&self, is_other: bool) -> Merge<'_> {
        Merge { locked: self, replaces: is_other && !self.contains(LockableField::ExternalIds) }
    }
}

/// Takes scraped data over, field by field.
pub(crate) struct Merge<'a> {
    locked: &'a LockedFields,
    /// The scraped data is of another title, so nothing of the old one stays.
    replaces: bool,
}

impl Merge<'_> {
    /// An item never loses its title.
    pub(crate) fn title(&self, current: &mut String, incoming: String) {
        if !incoming.is_empty() && !self.locked.contains(LockableField::Title) {
            *current = incoming;
        }
    }

    pub(crate) fn value<T>(&self, field: LockableField, current: &mut Option<T>, incoming: Option<T>) {
        if (self.replaces || incoming.is_some()) && !self.locked.contains(field) {
            *current = incoming;
        }
    }

    pub(crate) fn list<T>(&self, field: LockableField, current: &mut Vec<T>, incoming: Vec<T>) {
        if (self.replaces || !incoming.is_empty()) && !self.locked.contains(field) {
            *current = incoming;
        }
    }

    /// Tags can be the user's own, so they stay for another title too.
    pub(crate) fn tags(&self, current: &mut Vec<String>, incoming: Vec<String>) {
        if !incoming.is_empty() && !self.locked.contains(LockableField::Tags) {
            *current = incoming;
        }
    }

    /// Ids of other providers stay, so a scrape at one provider does not lose the link to another.
    pub(crate) fn ids(&self, current: &mut Vec<ExternalId>, incoming: Vec<ExternalId>) {
        self.by_provider(LockableField::ExternalIds, current, incoming, |id| &id.provider);
    }

    /// Ratings of other providers stay.
    pub(crate) fn ratings(&self, current: &mut Vec<Rating>, incoming: Vec<Rating>) {
        self.by_provider(LockableField::Ratings, current, incoming, |rating| &rating.provider);
    }

    fn by_provider<T>(
        &self,
        field: LockableField,
        current: &mut Vec<T>,
        incoming: Vec<T>,
        provider: impl Fn(&T) -> &Provider,
    ) {
        if self.locked.contains(field) {
            return;
        }
        if self.replaces {
            current.clear();
        }
        merge_by_provider(current, incoming, provider);
    }
}

fn merge_by_provider<T>(current: &mut Vec<T>, incoming: Vec<T>, provider: impl Fn(&T) -> &Provider) {
    for new in incoming {
        match current.iter_mut().find(|old| provider(old) == provider(&new)) {
            Some(old) => *old = new,
            None => current.push(new),
        }
    }
}
