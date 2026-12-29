//! The answer of a provider can take a while. An item that the user changed since then may be another title now.

use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::locks::LockedFields;
use mm_domain::movies::Movie;
use mm_domain::music::{Album, Artist};
use mm_domain::tv::Show;
use mm_store::Store;

use crate::series::Series;

/// A movie, show, album or artist at some moment.
#[derive(Clone)]
pub enum Title {
    Movie(Box<Movie>),
    Show(Box<Series>),
    Album(Box<Album>),
    Artist(Box<Artist>),
}

impl Title {
    pub fn load(store: &Store, item: ItemRef) -> mm_store::Result<Option<Self>> {
        Ok(match item {
            ItemRef::Movie(id) => store.movie(id)?.map(|movie| Self::Movie(Box::new(movie))),
            ItemRef::Show(id) => Series::load(store, id)?.map(|series| Self::Show(Box::new(series))),
            ItemRef::Album(id) => store.album(id)?.map(|album| Self::Album(Box::new(album))),
            ItemRef::Artist(id) => store.artist(id)?.map(|artist| Self::Artist(Box::new(artist))),
            _ => None,
        })
    }

    pub fn item(&self) -> ItemRef {
        match self {
            Self::Movie(movie) => ItemRef::Movie(movie.id),
            Self::Show(series) => ItemRef::Show(series.show.id),
            Self::Album(album) => ItemRef::Album(album.id),
            Self::Artist(artist) => ItemRef::Artist(artist.id),
        }
    }

    pub fn library(&self) -> LibraryId {
        match self {
            Self::Movie(movie) => movie.library_id,
            Self::Show(series) => series.show.library_id,
            Self::Album(album) => album.library_id,
            Self::Artist(artist) => artist.library_id,
        }
    }

    pub fn locked(&self) -> &LockedFields {
        match self {
            Self::Movie(movie) => &movie.locked,
            Self::Show(series) => &series.show.locked,
            Self::Album(album) => &album.locked,
            Self::Artist(artist) => &artist.locked,
        }
    }

    /// Whether what a provider said about this title does not count for `now` any more.
    pub fn is_outdated(&self, now: &Self) -> bool {
        match (self, now) {
            (Self::Movie(asked), Self::Movie(now)) => is_other_movie(asked, now),
            (Self::Show(asked), Self::Show(now)) => is_other_show(&asked.show, &now.show),
            (Self::Album(asked), Self::Album(now)) => is_other_album(asked, now),
            (Self::Artist(asked), Self::Artist(now)) => is_other_artist(asked, now),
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

pub fn is_other_album(asked: &Album, now: &Album) -> bool {
    let of = |album: &Album| (album.metadata.ids.clone(), album.metadata.title.clone(), album.metadata.year);
    asked.locked != now.locked || asked.artist_id != now.artist_id || of(asked) != of(now)
}

pub fn is_other_artist(asked: &Artist, now: &Artist) -> bool {
    let of = |artist: &Artist| (artist.metadata.ids.clone(), artist.metadata.name.clone());
    asked.locked != now.locked || of(asked) != of(now)
}
