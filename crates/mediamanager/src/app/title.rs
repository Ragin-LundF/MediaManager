//! One title of a library as the lists show it: a movie or a show.

use gpui_kit::SharedString;
use mm_domain::ids::{ItemRef, Timestamp};
use mm_domain::release::Resolution;
use mm_domain::rows::{AttentionFlag, Home, ImageRef, MovieRow, ShowRow};
use serde::{Deserialize, Serialize};

use super::spine::SpineColors;

/// What a collector sees missing. The order decides which one a cover shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gap {
    Episodes,
    Match,
    Poster,
    Nfo,
    Name,
    Backdrop,
}

impl Gap {
    pub const ALL: [Self; 6] = [Self::Episodes, Self::Match, Self::Poster, Self::Nfo, Self::Name, Self::Backdrop];
    pub const MOVIES: &[Self] = &[Self::Match, Self::Poster, Self::Nfo, Self::Name, Self::Backdrop];
    pub const SHOWS: &[Self] = &[Self::Episodes, Self::Match, Self::Poster, Self::Nfo, Self::Name];
}

#[derive(Debug, Clone)]
pub enum TitleRow {
    Movie(MovieRow),
    Show(ShowRow),
}

#[derive(Debug, Clone)]
pub struct Title {
    pub row: TitleRow,
    /// File name of the video, or the folder name of a show.
    pub file_name: SharedString,
    /// The files do not follow the naming rule.
    pub name_differs: bool,
    /// `None` without a poster, or when the colours come with the picture of the poster.
    pub spine: Option<SpineColors>,
    /// [`fold`]ed, for search.
    pub(super) search_text: String,
    /// [`fold`]ed and without a leading article.
    pub(super) sort_text: String,
    pub(super) sort_file: String,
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
        let file_name = file_name.into();
        let sort_text = sort_title.as_ref().map_or_else(|| without_article(title), |title| fold(title));
        let sort_file = fold(&file_name);
        let search_text = format!("{}\n{}\n{sort_file}", fold(title), fold(original.as_deref().unwrap_or_default()));
        Self { file_name, name_differs: false, spine: None, search_text, sort_text, sort_file, row }
    }

    /// A title of the library. `people` are all words to search for: titles and names, one per line.
    pub fn from_row(row: TitleRow, people: Option<&str>) -> Self {
        let (name, name_differs) = match &row {
            TitleRow::Movie(row) => (row.file_name.clone(), row.name_differs),
            TitleRow::Show(row) => (row.folder_name.clone(), row.name_differs),
        };
        let mut title = Self { name_differs, ..Self::new(row, name) };
        if let Some(people) = people {
            title.search_text.push('\n');
            title.search_text.push_str(&fold(people));
        }
        title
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

    pub fn home(&self) -> &Home {
        shared!(self, home)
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

    /// The user does not want to see it: no movie, or nothing to collect.
    pub fn is_hidden(&self) -> bool {
        *shared!(self, hidden)
    }

    /// Its files were deleted; a title on a drive that is away is not gone.
    pub fn is_gone(&self) -> bool {
        *shared!(self, gone)
    }

    /// Neither hidden nor gone: the library shows and counts it.
    pub fn is_listed(&self) -> bool {
        !self.is_hidden() && !self.is_gone()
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

    pub fn codec(&self) -> Option<&str> {
        match &self.row {
            TitleRow::Movie(row) => row.video_codec.as_deref(),
            TitleRow::Show(_) => None,
        }
    }

    pub fn certification(&self) -> Option<&str> {
        shared!(self, certification).as_deref()
    }

    /// Size of all videos in bytes.
    pub fn size(&self) -> Option<u64> {
        match &self.row {
            TitleRow::Movie(row) => Some(row.size),
            TitleRow::Show(_) => None,
        }
    }

    pub fn genres(&self) -> &[String] {
        shared!(self, genres)
    }

    pub fn tags(&self) -> &[String] {
        shared!(self, tags)
    }

    /// A show is watched when all of its episodes are.
    pub fn is_watched(&self) -> bool {
        match &self.row {
            TitleRow::Movie(row) => row.watched,
            TitleRow::Show(row) => row.episode_count > 0 && row.watched_count >= row.episode_count,
        }
    }

    /// The capital letter the title is filed under, `#` for digits and signs.
    pub fn letter(&self) -> char {
        let first = self.sort_text.chars().next().unwrap_or('#');
        if first.is_ascii_alphabetic() { first.to_ascii_uppercase() } else { '#' }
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
            Gap::Episodes => self.missing_episodes() > 0 && self.is_listed(),
            Gap::Match => flagged(AttentionFlag::Unidentified) || flagged(AttentionFlag::NeedsReview),
            Gap::Poster => flagged(AttentionFlag::MissingPoster),
            Gap::Nfo => flagged(AttentionFlag::MissingNfo),
            Gap::Name => self.name_differs && !self.is_gone(),
            Gap::Backdrop => flagged(AttentionFlag::MissingFanart),
        }
    }

    /// The gap to show where there is room for one.
    pub fn first_gap(&self) -> Option<Gap> {
        Gap::ALL.into_iter().find(|gap| self.has(*gap))
    }
}

fn without_article(title: &str) -> String {
    let title = fold(title);
    let article = ["the ", "a ", "an ", "der ", "die ", "das "].iter().find(|article| title.starts_with(**article));
    article.map_or(title.clone(), |article| title[article.len()..].to_owned())
}

/// Lower case without accents, so that "fahrmann" finds "Fährmann" and "Über" stands with the U.
pub fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for letter in text.chars().flat_map(char::to_lowercase) {
        match letter {
            'à'..='å' | 'ā' | 'ă' | 'ą' => folded.push('a'),
            'ç' | 'ć' | 'č' => folded.push('c'),
            'è'..='ë' | 'ē' | 'ę' | 'ě' => folded.push('e'),
            'ì'..='ï' | 'ı' => folded.push('i'),
            'ñ' | 'ń' | 'ň' => folded.push('n'),
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => folded.push('o'),
            'ù'..='ü' | 'ū' | 'ů' | 'ű' => folded.push('u'),
            'ý' | 'ÿ' => folded.push('y'),
            'š' | 'ś' | 'ş' => folded.push('s'),
            'ž' | 'ź' | 'ż' => folded.push('z'),
            'ł' => folded.push('l'),
            'ř' => folded.push('r'),
            'æ' => folded.push_str("ae"),
            'œ' => folded.push_str("oe"),
            'ß' => folded.push_str("ss"),
            // macOS writes accents in file names as marks of their own.
            '\u{300}'..='\u{36f}' => {}
            _ => folded.push(letter),
        }
    }
    folded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_do_not_count() {
        assert_eq!(fold("Der letzte FÄHRMANN"), "der letzte fahrmann");
        assert_eq!(fold("Fa\u{308}hre Straße Œuvre"), "fahre strasse oeuvre");
        assert_eq!(fold("千と千尋"), "千と千尋");
    }
}
