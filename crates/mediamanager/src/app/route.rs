//! Every page of the main window. Settings are a window of their own.

use std::sync::Arc;

use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{ItemRef, LibraryId, MovieId, MovieSetId, ShowId};

use super::criteria::Criterion;
use super::library_look::Order;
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
    Set(LibraryId, MovieSetId),
    /// The texts of a set, or a new one: [`MovieSetId::NEW`].
    EditSet(LibraryId, MovieSetId),
    /// The files of a library that have no title yet, or the given titles.
    Match(LibraryId, Option<Arc<[ItemRef]>>),
    Edit(ItemRef),
    /// What several titles have in common.
    EditMany(LibraryId, Arc<[ItemRef]>),
    Artwork(ItemRef, ArtworkKind),
    /// The files of a library whose names differ, or the given titles.
    Rename(LibraryId, Option<Arc<[ItemRef]>>),
    RenameHistory,
    /// Movies of all libraries that are there more than once.
    Duplicates,
    /// What happened while the app is open.
    Log,
    FirstRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Show {
    pub gap: Option<Gap>,
    pub text: String,
    pub criteria: Vec<Criterion>,
    /// `None` keeps the order.
    pub order: Option<Order>,
}

impl Route {
    /// Pages that are there to change something.
    pub fn is_for_changes(&self) -> bool {
        matches!(
            self,
            Self::EditSet(..)
                | Self::Match(..)
                | Self::Edit(_)
                | Self::EditMany(..)
                | Self::Artwork(..)
                | Self::Rename(..)
                | Self::RenameHistory
        )
    }

    pub fn library(id: LibraryId) -> Self {
        Self::Library { id, show: None }
    }
}
