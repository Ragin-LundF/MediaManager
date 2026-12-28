//! One title of a library as the lists show it: a movie or a show.

use gpui_kit::{Rgba, SharedString};
use mm_domain::ids::{ItemRef, Timestamp};
use mm_domain::release::Resolution;
use mm_domain::rows::{AttentionFlag, ImageRef, MovieRow, ShowRow};

/// What a collector sees missing. The order decides which one a cover shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gap {
    Episodes,
    Match,
    Poster,
    Nfo,
    Name,
    Backdrop,
}

impl Gap {
    pub const MOVIES: &[Self] = &[Self::Match, Self::Poster, Self::Nfo, Self::Name, Self::Backdrop];
    pub const SHOWS: &[Self] = &[Self::Episodes, Self::Match, Self::Poster, Self::Nfo, Self::Name];
}

#[derive(Debug, Clone)]
pub enum TitleRow {
    Movie(MovieRow),
    Show(ShowRow),
}

/// Colours of the back of a case, taken from its poster.
#[derive(Debug, Clone, Copy)]
pub struct SpineColors {
    pub background: Rgba,
    pub band: Rgba,
    /// At least 4.5:1 on `background`.
    pub ink: Rgba,
}

#[derive(Debug, Clone)]
pub struct Title {
    pub row: TitleRow,
    /// File name of the video, or the folder name of a show.
    pub file_name: SharedString,
    /// The files do not follow the naming rule.
    pub name_differs: bool,
    /// `None` without a poster.
    pub spine: Option<SpineColors>,
    /// Lower case, for search.
    pub(super) search_text: String,
    /// Lower case and without a leading article.
    pub(super) sort_text: String,
}

/// Reads a field that movie and show rows share.
macro_rules! shared {
    ($title:expr, $field:ident) => {
        match &$title.row {
            TitleRow::Movie(row) => &row.$field,
            TitleRow::Show(row) => &row.$field,
        }
    };
}

impl Title {
    pub fn new(row: TitleRow, file_name: impl Into<SharedString>) -> Self {
        let (title, sort_title, original) = match &row {
            TitleRow::Movie(row) => (&row.title, &row.sort_title, &row.original_title),
            TitleRow::Show(row) => (&row.title, &row.sort_title, &row.original_title),
        };
        let sort_text = sort_title.as_ref().map_or_else(|| without_article(title), |title| title.to_lowercase());
        let search_text = format!("{}\n{}", title, original.as_deref().unwrap_or_default()).to_lowercase();
        Self { file_name: file_name.into(), name_differs: false, spine: None, search_text, sort_text, row }
    }

    pub fn item(&self) -> ItemRef {
        match &self.row {
            TitleRow::Movie(row) => ItemRef::Movie(row.id),
            TitleRow::Show(row) => ItemRef::Show(row.id),
        }
    }

    pub fn name(&self) -> &str {
        shared!(self, title)
    }

    pub fn year(&self) -> Option<u16> {
        *shared!(self, year)
    }

    pub fn poster(&self) -> Option<ImageRef> {
        *shared!(self, poster)
    }

    pub fn rating(&self) -> Option<f32> {
        *shared!(self, rating)
    }

    pub fn added(&self) -> Timestamp {
        *shared!(self, added)
    }

    pub fn attention(&self) -> &[AttentionFlag] {
        shared!(self, attention)
    }

    pub fn runtime_minutes(&self) -> Option<u32> {
        match &self.row {
            TitleRow::Movie(row) => row.runtime_minutes,
            TitleRow::Show(_) => None,
        }
    }

    pub fn resolution(&self) -> Option<Resolution> {
        match &self.row {
            TitleRow::Movie(row) => row.resolution,
            TitleRow::Show(_) => None,
        }
    }

    pub fn missing_episodes(&self) -> u32 {
        match &self.row {
            TitleRow::Movie(_) => 0,
            TitleRow::Show(row) => row.missing_count,
        }
    }

    pub fn has(&self, gap: Gap) -> bool {
        let flagged = |flag| self.attention().contains(&flag);
        match gap {
            Gap::Episodes => self.missing_episodes() > 0,
            Gap::Match => flagged(AttentionFlag::Unidentified) || flagged(AttentionFlag::NeedsReview),
            Gap::Poster => flagged(AttentionFlag::MissingPoster),
            Gap::Nfo => flagged(AttentionFlag::MissingNfo),
            Gap::Name => self.name_differs,
            Gap::Backdrop => flagged(AttentionFlag::MissingFanart),
        }
    }

    /// The gap to show where there is room for one.
    pub fn first_gap(&self) -> Option<Gap> {
        [Gap::Episodes, Gap::Match, Gap::Poster, Gap::Nfo, Gap::Name, Gap::Backdrop]
            .into_iter()
            .find(|gap| self.has(*gap))
    }
}

fn without_article(title: &str) -> String {
    let title = title.to_lowercase();
    let article = ["the ", "a ", "an ", "der ", "die ", "das "].iter().find(|article| title.starts_with(**article));
    article.map_or(title.clone(), |article| title[article.len()..].to_owned())
}
