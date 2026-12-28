//! Which lock protects which field.

use std::collections::BTreeSet;

use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::movies::MovieMetadata;
use mm_domain::tv::{EpisodeMetadata, SeasonMetadata, ShowMetadata};

pub trait Fields: Sized + Default {
    /// Takes over what is different between `before` and `after`, and gives the locks of these fields.
    fn take_changes(&mut self, before: &Self, after: &Self) -> BTreeSet<LockableField>;

    /// Forgets everything but the tags and what is locked: it is about another title.
    fn forget(&mut self, locked: &LockedFields);
}

macro_rules! fields {
    ($type:ident { $($field:ident: $lock:ident),+ $(,)? }) => {
        impl Fields for $type {
            fn take_changes(&mut self, before: &Self, after: &Self) -> BTreeSet<LockableField> {
                // Does not compile when a field is forgotten here.
                let Self { $($field),+ } = after;
                let mut changed = BTreeSet::new();
                $(if before.$field != *$field {
                    self.$field = $field.clone();
                    changed.insert(LockableField::$lock);
                })+
                changed
            }

            fn forget(&mut self, locked: &LockedFields) {
                let old = std::mem::take(self);
                $(if locked.contains(LockableField::$lock) || LockableField::$lock == LockableField::Tags {
                    self.$field = old.$field;
                })+
            }
        }
    };
}

fields!(MovieMetadata {
    title: Title,
    original_title: OriginalTitle,
    sort_title: SortTitle,
    tagline: Tagline,
    plot: Plot,
    outline: Plot,
    year: ReleaseDate,
    release_date: ReleaseDate,
    runtime_minutes: Runtime,
    certification: Certification,
    genres: Genres,
    tags: Tags,
    studios: Studios,
    countries: Countries,
    spoken_languages: Languages,
    ratings: Ratings,
    top250: Ratings,
    ids: ExternalIds,
    cast: Cast,
    crew: Crew,
    trailers: Trailers,
    set: MovieSet,
});

fields!(ShowMetadata {
    title: Title,
    original_title: OriginalTitle,
    sort_title: SortTitle,
    tagline: Tagline,
    plot: Plot,
    outline: Plot,
    year: ReleaseDate,
    first_aired: ReleaseDate,
    ended: ReleaseDate,
    status: Status,
    runtime_minutes: Runtime,
    certification: Certification,
    genres: Genres,
    tags: Tags,
    studios: Studios,
    countries: Countries,
    ratings: Ratings,
    ids: ExternalIds,
    cast: Cast,
    crew: Crew,
    trailers: Trailers,
});

fields!(SeasonMetadata { title: Title, plot: Plot, first_aired: ReleaseDate, ids: ExternalIds });

fields!(EpisodeMetadata {
    title: Title,
    original_title: OriginalTitle,
    plot: Plot,
    outline: Plot,
    first_aired: ReleaseDate,
    runtime_minutes: Runtime,
    tags: Tags,
    ratings: Ratings,
    ids: ExternalIds,
    cast: Cast,
    crew: Crew,
});
