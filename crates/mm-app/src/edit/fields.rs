//! Which lock protects which field.

use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::movies::MovieMetadata;
use mm_domain::tv::{EpisodeMetadata, SeasonMetadata, ShowMetadata};

pub trait Fields: Sized + Default {
    /// Takes over what is different between `before` and `after`.
    fn take_changes(&mut self, before: &Self, after: &Self);

    /// Forgets everything but the tags and what is locked: it is about another title.
    fn forget(&mut self, locked: &LockedFields);

    /// Takes back every field that `old` had something in. Ids of further providers stay.
    fn keep_filled(&mut self, old: Self);
}

macro_rules! fields {
    ($type:ident { $($field:ident: $lock:ident),+ $(,)? }) => {
        impl Fields for $type {
            fn take_changes(&mut self, before: &Self, after: &Self) {
                // Does not compile when a field is forgotten here.
                let Self { $($field),+ } = after;
                $(if before.$field != *$field {
                    self.$field = $field.clone();
                })+
            }

            fn forget(&mut self, locked: &LockedFields) {
                let old = std::mem::take(self);
                $(if locked.contains(LockableField::$lock) || LockableField::$lock == LockableField::Tags {
                    self.$field = old.$field;
                })+
            }

            fn keep_filled(&mut self, old: Self) {
                let (empty, found) = (Self::default(), std::mem::take(&mut self.ids));
                $(if old.$field != empty.$field {
                    self.$field = old.$field;
                })+
                for id in found {
                    if self.ids.iter().all(|known| known.provider != id.provider) {
                        self.ids.push(id);
                    }
                }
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
