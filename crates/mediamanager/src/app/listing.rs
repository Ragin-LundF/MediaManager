//! What a list of a library shows: that decides its columns, gaps, sorting and layouts.

use mm_domain::library::LibraryKind;
use serde::{Deserialize, Serialize};

use super::field::Field;
use super::library_look::Layout;
use super::title::Gap;

/// Saved with the columns of the table, under the names of the kinds of libraries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Listing {
    Movies,
    Tv,
    Mixed,
    #[serde(rename = "music")]
    Albums,
    Artists,
}

impl Listing {
    /// `of_artists` counts only for music.
    pub fn of(kind: LibraryKind, of_artists: bool) -> Self {
        match kind {
            LibraryKind::Movies => Self::Movies,
            LibraryKind::Tv => Self::Tv,
            LibraryKind::Mixed => Self::Mixed,
            LibraryKind::Music if of_artists => Self::Artists,
            LibraryKind::Music => Self::Albums,
        }
    }

    pub fn is_music(self) -> bool {
        matches!(self, Self::Albums | Self::Artists)
    }

    pub fn gaps(self) -> &'static [Gap] {
        match self {
            Self::Movies => &[Gap::Damaged, Gap::Match, Gap::Poster, Gap::Nfo, Gap::Name, Gap::Backdrop],
            Self::Tv => &[Gap::Damaged, Gap::Episodes, Gap::Match, Gap::Poster, Gap::Nfo, Gap::Name],
            Self::Mixed => &[Gap::Damaged, Gap::Episodes, Gap::Match, Gap::Poster, Gap::Nfo, Gap::Name, Gap::Backdrop],
            Self::Albums => &[Gap::Match, Gap::Poster, Gap::Nfo, Gap::Name, Gap::Tags],
            Self::Artists => &[Gap::Match, Gap::Poster, Gap::Nfo, Gap::Name],
        }
    }

    /// Offered by the sort menu; the table sorts by every column.
    pub fn sorts(self) -> &'static [Field] {
        match self {
            Self::Movies | Self::Tv | Self::Mixed => {
                &[Field::Added, Field::Title, Field::Year, Field::Rating, Field::Runtime]
            }
            Self::Albums => &[Field::Added, Field::Artist, Field::Title, Field::Year],
            Self::Artists => &[Field::Title, Field::Added],
        }
    }

    pub fn layouts(self) -> &'static [Layout] {
        match self {
            Self::Movies | Self::Tv | Self::Mixed => &[Layout::Posters, Layout::Shelf, Layout::Table, Layout::Folders],
            Self::Albums => &[Layout::Posters, Layout::Table, Layout::Folders],
            // Many have no folder of their own.
            Self::Artists => &[Layout::Posters, Layout::Table],
        }
    }

    /// The layout to use for a library that wants `layout`.
    pub fn layout(self, layout: Layout) -> Layout {
        if self.layouts().contains(&layout) { layout } else { Layout::Posters }
    }

    pub fn next_layout(self, layout: Layout) -> Layout {
        let layout = self.layout(layout);
        let mut after = self.layouts().iter().skip_while(|known| **known != layout).skip(1);
        after.next().copied().unwrap_or_default()
    }
}
