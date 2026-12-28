//! What titles are sorted by, and what a table column shows.

use std::cmp::{Ordering, Reverse};

use mm_domain::library::LibraryKind;
use serde::{Deserialize, Serialize};

use super::title::{Gap, Title, TitleRow};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Added,
    Title,
    Year,
    Runtime,
    Seasons,
    Episodes,
    Resolution,
    Codec,
    Genres,
    Rating,
    Watched,
    Gaps,
    File,
    Size,
}

impl Field {
    /// Offered by the sort menu; the table sorts by every column.
    pub const SORTS: [Self; 5] = [Self::Added, Self::Title, Self::Year, Self::Rating, Self::Runtime];

    /// All table columns after the title, in the order of the table.
    pub fn columns(kind: LibraryKind) -> &'static [Self] {
        match kind {
            LibraryKind::Movies => &[
                Self::Year,
                Self::Runtime,
                Self::Resolution,
                Self::Codec,
                Self::Genres,
                Self::Rating,
                Self::Watched,
                Self::Added,
                Self::Gaps,
                Self::File,
                Self::Size,
            ],
            LibraryKind::Tv => &[
                Self::Year,
                Self::Seasons,
                Self::Episodes,
                Self::Genres,
                Self::Rating,
                Self::Watched,
                Self::Added,
                Self::Gaps,
                Self::File,
            ],
            LibraryKind::Mixed => &[
                Self::Year,
                Self::Runtime,
                Self::Seasons,
                Self::Episodes,
                Self::Resolution,
                Self::Codec,
                Self::Genres,
                Self::Rating,
                Self::Watched,
                Self::Added,
                Self::Gaps,
                Self::File,
                Self::Size,
            ],
        }
    }

    pub fn is_shown_at_first(self) -> bool {
        !matches!(self, Self::Codec | Self::Genres | Self::Watched | Self::Added)
    }

    /// Text goes from A to Z; of everything else the most, best or newest comes first.
    pub fn starts_high(self) -> bool {
        !matches!(self, Self::Title | Self::File | Self::Genres | Self::Codec)
    }

    /// Smallest first; titles without a value come last in both directions.
    pub fn compare(self, a: &Title, b: &Title, high_first: bool) -> Ordering {
        match self {
            Self::Added => order(&a.added(), &b.added(), high_first),
            Self::Title => order(&a.sort_text, &b.sort_text, high_first),
            Self::File => order(&a.sort_file, &b.sort_file, high_first),
            Self::Gaps => order(&gaps(a), &gaps(b), high_first),
            Self::Rating => {
                // Ratings have one or two decimals; whole hundredths make them comparable.
                #[expect(clippy::cast_possible_truncation, reason = "0 to 1000")]
                let hundredths = |title: &Title| title.rating().map(|rating| (rating * 100.).round() as i32);
                known_first(hundredths(a), hundredths(b), high_first)
            }
            Self::Year => known_first(a.year(), b.year(), high_first),
            Self::Runtime => known_first(a.runtime_minutes(), b.runtime_minutes(), high_first),
            Self::Resolution => known_first(a.resolution(), b.resolution(), high_first),
            Self::Seasons => known_first(show(a, |row| row.season_count), show(b, |row| row.season_count), high_first),
            Self::Episodes => {
                known_first(show(a, |row| row.episode_count), show(b, |row| row.episode_count), high_first)
            }
            Self::Watched => order(&watched_share(a), &watched_share(b), high_first),
            Self::Codec => known_first(a.codec(), b.codec(), high_first),
            Self::Genres => known_first(a.genres().first(), b.genres().first(), high_first),
            Self::Size => known_first(a.size(), b.size(), high_first),
        }
    }
}

fn order<T: Ord>(a: &T, b: &T, high_first: bool) -> Ordering {
    if high_first { b.cmp(a) } else { a.cmp(b) }
}

fn known_first<T: Ord>(a: Option<T>, b: Option<T>, high_first: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => order(&a, &b, high_first),
        (a, b) => Reverse(a.is_some()).cmp(&Reverse(b.is_some())),
    }
}

fn show(title: &Title, count: impl Fn(&mm_domain::rows::ShowRow) -> u32) -> Option<u32> {
    match &title.row {
        TitleRow::Movie(_) => None,
        TitleRow::Show(row) => Some(count(row)),
    }
}

fn gaps(title: &Title) -> usize {
    Gap::ALL.into_iter().filter(|gap| title.has(*gap)).count()
}

/// Per mille.
fn watched_share(title: &Title) -> u32 {
    match &title.row {
        TitleRow::Movie(row) => u32::from(row.watched) * 1000,
        TitleRow::Show(row) => row.watched_count * 1000 / row.episode_count.max(1),
    }
}
