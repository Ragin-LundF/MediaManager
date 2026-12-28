//! Every page of the main window. Settings are a window of their own.

use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, LibraryId, MovieId, ShowId};

use super::title::Gap;

#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    /// A library; `show` replaces what it filters by, `None` leaves it as it was.
    Library {
        id: LibraryId,
        show: Option<Show>,
    },
    Movie(MovieId),
    Show(ShowId),
    Sets(LibraryId),
    /// The files of a library that have no title yet.
    Match(LibraryId),
    Edit(ItemRef),
    Artwork(ItemRef, ArtworkKind),
    Rename(LibraryId),
    RenameHistory,
    FirstRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Show {
    pub gap: Option<Gap>,
    pub text: String,
}

impl Route {
    pub fn library(id: LibraryId) -> Self {
        Self::Library { id, show: None }
    }
}
