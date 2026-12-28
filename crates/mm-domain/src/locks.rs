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

/// The merge rule: a locked field stays, and a provider without a value never erases an existing one.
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

    pub(crate) fn merge_text(&self, field: LockableField, current: &mut String, incoming: String) {
        if !incoming.is_empty() && !self.contains(field) {
            *current = incoming;
        }
    }

    pub(crate) fn merge_value<T>(&self, field: LockableField, current: &mut Option<T>, incoming: Option<T>) {
        if incoming.is_some() && !self.contains(field) {
            *current = incoming;
        }
    }

    pub(crate) fn merge_list<T>(&self, field: LockableField, current: &mut Vec<T>, incoming: Vec<T>) {
        if !incoming.is_empty() && !self.contains(field) {
            *current = incoming;
        }
    }

    /// Ids of other providers stay, so a scrape at one provider does not lose the link to another.
    pub(crate) fn merge_ids(&self, current: &mut Vec<ExternalId>, incoming: Vec<ExternalId>) {
        if !self.contains(LockableField::ExternalIds) {
            merge_by_provider(current, incoming, |id| &id.provider);
        }
    }

    /// Ratings of other providers stay.
    pub(crate) fn merge_ratings(&self, current: &mut Vec<Rating>, incoming: Vec<Rating>) {
        if !self.contains(LockableField::Ratings) {
            merge_by_provider(current, incoming, |rating| &rating.provider);
        }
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
