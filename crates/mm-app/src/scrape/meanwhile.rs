//! The answer of a provider can take a while. An item that the user changed since then may be another title now.

use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::locks::LockedFields;
use mm_domain::movies::Movie;
use mm_domain::tv::Show;
use mm_store::Store;

use crate::series::Series;

/// A movie or show at some moment.
#[derive(Clone)]
pub enum Title {
    Movie(Box<Movie>),
    Show(Box<Series>),
}

impl Title {
    pub fn load(store: &Store, item: ItemRef) -> mm_store::Result<Option<Self>> {
        Ok(match item {
            ItemRef::Movie(id) => store.movie(id)?.map(|movie| Self::Movie(Box::new(movie))),
            ItemRef::Show(id) => Series::load(store, id)?.map(|series| Self::Show(Box::new(series))),
            ItemRef::MovieSet(_) | ItemRef::Season(_) | ItemRef::Episode(_) => None,
        })
    }

    pub fn library(&self) -> LibraryId {
        match self {
            Self::Movie(movie) => movie.library_id,
            Self::Show(series) => series.show.library_id,
        }
    }

    pub fn locked(&self) -> &LockedFields {
        match self {
            Self::Movie(movie) => &movie.locked,
            Self::Show(series) => &series.show.locked,
        }
    }

    /// Whether what a provider said about this title does not count for `now` any more.
    pub fn is_outdated(&self, now: &Self) -> bool {
        match (self, now) {
            (Self::Movie(asked), Self::Movie(now)) => is_other_movie(asked, now),
            (Self::Show(asked), Self::Show(now)) => is_other_show(&asked.show, &now.show),
            _ => true,
        }
    }
}

pub fn is_other_movie(asked: &Movie, now: &Movie) -> bool {
    let of = |movie: &Movie| (movie.metadata.ids.clone(), movie.metadata.title.clone(), movie.metadata.year);
    asked.locked != now.locked || of(asked) != of(now)
}

pub fn is_other_show(asked: &Show, now: &Show) -> bool {
    let of = |show: &Show| (show.metadata.ids.clone(), show.metadata.title.clone(), show.metadata.year);
    let order = |show: &Show| (show.order, show.alternative.clone());
    asked.locked != now.locked || order(asked) != order(now) || of(asked) != of(now)
}
