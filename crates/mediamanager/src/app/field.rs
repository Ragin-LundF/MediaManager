//! What titles are sorted by, and what a table column shows.

use std::cmp::{Ordering, Reverse};
use std::path::Path;

use mm_domain::rows::{AlbumRow, ShowRow};
use serde::{Deserialize, Serialize};

use super::listing::Listing;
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
    Artist,
    Albums,
    Discs,
    Tracks,
    Length,
    Format,
    Label,
    /// Where an album lies, or whether an artist has a folder.
    Folder,
}

impl Field {
    /// All table columns after the title, in the order of the table.
    pub fn columns(listing: Listing) -> &'static [Self] {
        match listing {
            Listing::Movies => &[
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
            Listing::Tv => &[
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
            Listing::Mixed => &[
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
            Listing::Albums => &[
                Self::Artist,
                Self::Year,
                Self::Genres,
                Self::Discs,
                Self::Tracks,
                Self::Length,
                Self::Format,
                Self::Label,
                Self::Rating,
                Self::Added,
                Self::Gaps,
                Self::Folder,
                Self::Size,
            ],
            Listing::Artists => {
                &[Self::Albums, Self::Tracks, Self::Genres, Self::Folder, Self::Added, Self::Gaps, Self::Size]
            }
        }
    }

    pub fn is_shown_at_first(self, listing: Listing) -> bool {
        match listing {
            Listing::Albums => !matches!(self, Self::Discs | Self::Label | Self::Rating | Self::Folder | Self::Size),
            Listing::Artists => !matches!(self, Self::Added | Self::Size),
            _ => !matches!(self, Self::Codec | Self::Genres | Self::Watched | Self::Added),
        }
    }

    /// Text goes from A to Z; of everything else the most, best or newest comes first.
    pub fn starts_high(self) -> bool {
        !matches!(
            self,
            Self::Title
                | Self::File
                | Self::Genres
                | Self::Codec
                | Self::Artist
                | Self::Format
                | Self::Label
                | Self::Folder
        )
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
            // The albums of an artist stand in the order they came out.
            Self::Artist => {
                order(&a.sort_artist, &b.sort_artist, high_first).then_with(|| known_first(a.year(), b.year(), false))
            }
            Self::Albums => known_first(albums(a), albums(b), high_first),
            Self::Discs => known_first(album(a, |row| row.disc_count), album(b, |row| row.disc_count), high_first),
            Self::Tracks => known_first(tracks(a), tracks(b), high_first),
            Self::Length => {
                known_first(album(a, |row| row.duration_seconds), album(b, |row| row.duration_seconds), high_first)
            }
            Self::Format => known_first(first_format(a), first_format(b), high_first),
            Self::Label => known_first(first_label(a), first_label(b), high_first),
            Self::Folder => known_first(folder(a), folder(b), high_first),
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

fn show(title: &Title, count: impl Fn(&ShowRow) -> u32) -> Option<u32> {
    match &title.row {
        TitleRow::Show(row) => Some(count(row)),
        _ => None,
    }
}

fn album(title: &Title, count: impl Fn(&AlbumRow) -> u32) -> Option<u32> {
    match &title.row {
        TitleRow::Album(row) => Some(count(row)),
        _ => None,
    }
}

fn albums(title: &Title) -> Option<u32> {
    match &title.row {
        TitleRow::Artist(row) => Some(row.album_count),
        _ => None,
    }
}

fn tracks(title: &Title) -> Option<u32> {
    match &title.row {
        TitleRow::Album(row) => Some(row.track_count),
        TitleRow::Artist(row) => Some(row.track_count),
        _ => None,
    }
}

fn first_format(title: &Title) -> Option<&str> {
    match &title.row {
        TitleRow::Album(row) => row.formats.first().map(String::as_str),
        _ => None,
    }
}

fn first_label(title: &Title) -> Option<&str> {
    match &title.row {
        TitleRow::Album(row) => row.labels.first().map(String::as_str),
        _ => None,
    }
}

/// Artists without a folder come last.
fn folder(title: &Title) -> Option<&Path> {
    match &title.row {
        TitleRow::Artist(row) => row.has_folder.then_some(Path::new("")),
        _ => Some(&title.home().folder),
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
        TitleRow::Album(_) | TitleRow::Artist(_) => 0,
    }
}
