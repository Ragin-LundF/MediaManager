//! One title of a library as the lists show it: a movie, a show, an album or an artist.

use gpui_kit::SharedString;
use mm_domain::ids::{ArtistId, ItemRef, RootId, Timestamp};
use mm_domain::music::VARIOUS_ARTISTS;
use mm_domain::release::Resolution;
use mm_domain::rows::{AlbumRow, ArtistRow, AttentionFlag, Home, ImageRef, MovieRow, ShowRow};
use serde::{Deserialize, Serialize};

use super::field::Field;
use super::listing::Listing;
use super::spine::SpineColors;

/// What a collector sees missing. The order decides which one a cover shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gap {
    Damaged,
    Episodes,
    Match,
    Poster,
    Nfo,
    Name,
    Backdrop,
    /// The tags of the tracks do not say what they should.
    Tags,
}

impl Gap {
    pub const ALL: [Self; 8] =
        [Self::Damaged, Self::Episodes, Self::Match, Self::Poster, Self::Nfo, Self::Name, Self::Backdrop, Self::Tags];
}

#[derive(Debug, Clone)]
pub enum TitleRow {
    Movie(MovieRow),
    Show(ShowRow),
    Album(AlbumRow),
    Artist(ArtistRow),
}

#[derive(Debug, Clone)]
pub struct Title {
    pub row: TitleRow,
    /// File name of the video, or the folder name of a show or album.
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
    /// The artist of an album, like `sort_text`. Empty for everything else.
    pub(super) sort_artist: String,
}

/// Reads a field that all rows share.
macro_rules! shared {
    ($title:expr, $field:ident) => {
        match &$title.row {
            TitleRow::Movie(row) => &row.$field,
            TitleRow::Show(row) => &row.$field,
            TitleRow::Album(row) => &row.$field,
            TitleRow::Artist(row) => &row.$field,
        }
    };
}

/// Artists lie in no one folder.
static NOWHERE: Home = Home { root: RootId::NEW, folder: std::path::PathBuf::new(), is_shared: false };

impl Title {
    pub fn new(row: TitleRow, file_name: impl Into<SharedString>) -> Self {
        let (title, sort_title, other) = match &row {
            TitleRow::Movie(row) => (&row.title, &row.sort_title, row.original_title.clone().unwrap_or_default()),
            TitleRow::Show(row) => (&row.title, &row.sort_title, row.original_title.clone().unwrap_or_default()),
            TitleRow::Album(row) => (&row.title, &row.sort_title, format!("{}\n{}", row.artist, row.labels.join("\n"))),
            TitleRow::Artist(row) => (&row.name, &row.sort_name, row.sort_name.clone().unwrap_or_default()),
        };
        let file_name = file_name.into();
        let sort_text = sort_title.as_ref().map_or_else(|| without_article(title), |title| fold(title));
        let sort_artist = match &row {
            TitleRow::Album(row) => without_article(&row.artist),
            _ => String::new(),
        };
        let sort_file = fold(&file_name);
        let search_text = format!("{}\n{}\n{sort_file}", fold(title), fold(&other));
        Self { file_name, name_differs: false, spine: None, search_text, sort_text, sort_file, sort_artist, row }
    }

    /// A title of the library. `people` are all words to search for: titles and names, one per line.
    pub fn from_row(row: TitleRow, people: Option<&str>) -> Self {
        let (name, name_differs) = match &row {
            TitleRow::Movie(row) => (row.file_name.clone(), row.name_differs),
            TitleRow::Show(row) => (row.folder_name.clone(), row.name_differs),
            TitleRow::Album(row) => {
                let folder = row.home.folder.file_name();
                (folder.map_or_else(|| row.title.clone(), |name| name.to_string_lossy().into_owned()), row.name_differs)
            }
            TitleRow::Artist(row) => (String::new(), row.name_differs),
        };
        let mut title = Self { name_differs, ..Self::new(row, name) };
        if let Some(people) = people {
            title.search_text.push('\n');
            title.search_text.push_str(&fold(people));
        }
        title
    }

    /// An album that is sorted by this name of its artist, as the artist is.
    pub fn by_artist(mut self, sort_name: Option<&str>) -> Self {
        if let Some(name) = sort_name {
            self.sort_artist = fold(name);
        }
        self
    }

    pub fn item(&self) -> ItemRef {
        match &self.row {
            TitleRow::Movie(row) => ItemRef::Movie(row.id),
            TitleRow::Show(row) => ItemRef::Show(row.id),
            TitleRow::Album(row) => ItemRef::Album(row.id),
            TitleRow::Artist(row) => ItemRef::Artist(row.id),
        }
    }

    /// The list that such a title stands in.
    pub fn listing(&self) -> Listing {
        match &self.row {
            TitleRow::Movie(_) => Listing::Movies,
            TitleRow::Show(_) => Listing::Tv,
            TitleRow::Album(_) => Listing::Albums,
            TitleRow::Artist(_) => Listing::Artists,
        }
    }

    pub fn is_music(&self) -> bool {
        self.listing().is_music()
    }

    pub fn name(&self) -> &str {
        match &self.row {
            TitleRow::Movie(row) => &row.title,
            TitleRow::Show(row) => &row.title,
            TitleRow::Album(row) => &row.title,
            TitleRow::Artist(row) => &row.name,
        }
    }

    /// The artist of an album.
    pub fn artist(&self) -> Option<(ArtistId, &str)> {
        match &self.row {
            TitleRow::Album(row) => Some((row.artist_id, &row.artist)),
            _ => None,
        }
    }

    pub fn year(&self) -> Option<u16> {
        match &self.row {
            TitleRow::Movie(row) => row.year,
            TitleRow::Show(row) => row.year,
            TitleRow::Album(row) => row.year,
            TitleRow::Artist(_) => None,
        }
    }

    pub fn poster(&self) -> Option<ImageRef> {
        match &self.row {
            TitleRow::Movie(row) => row.poster,
            TitleRow::Show(row) => row.poster,
            TitleRow::Album(row) => row.cover,
            TitleRow::Artist(row) => row.picture,
        }
    }

    pub fn home(&self) -> &Home {
        match &self.row {
            TitleRow::Movie(row) => &row.home,
            TitleRow::Show(row) => &row.home,
            TitleRow::Album(row) => &row.home,
            TitleRow::Artist(_) => &NOWHERE,
        }
    }

    pub fn rating(&self) -> Option<f32> {
        match &self.row {
            TitleRow::Movie(row) => row.rating,
            TitleRow::Show(row) => row.rating,
            TitleRow::Album(row) => row.rating,
            TitleRow::Artist(_) => None,
        }
    }

    pub fn added(&self) -> Timestamp {
        *shared!(self, added)
    }

    pub fn attention(&self) -> &[AttentionFlag] {
        shared!(self, attention)
    }

    /// The user does not want to see it: no movie, or nothing to collect.
    pub fn is_hidden(&self) -> bool {
        match &self.row {
            TitleRow::Movie(row) => row.hidden,
            TitleRow::Show(row) => row.hidden,
            TitleRow::Album(_) | TitleRow::Artist(_) => false,
        }
    }

    /// Its files were deleted; a title on a drive that is away is not gone.
    pub fn is_gone(&self) -> bool {
        match &self.row {
            TitleRow::Movie(row) => row.gone,
            TitleRow::Show(row) => row.gone,
            TitleRow::Album(row) => row.gone,
            TitleRow::Artist(_) => false,
        }
    }

    /// Neither hidden nor gone: the library shows and counts it.
    pub fn is_listed(&self) -> bool {
        !self.is_hidden() && !self.is_gone()
    }

    pub fn runtime_minutes(&self) -> Option<u32> {
        match &self.row {
            TitleRow::Movie(row) => row.runtime_minutes,
            _ => None,
        }
    }

    pub fn resolution(&self) -> Option<Resolution> {
        match &self.row {
            TitleRow::Movie(row) => row.resolution,
            _ => None,
        }
    }

    pub fn codec(&self) -> Option<&str> {
        match &self.row {
            TitleRow::Movie(row) => row.video_codec.as_deref(),
            _ => None,
        }
    }

    pub fn certification(&self) -> Option<&str> {
        match &self.row {
            TitleRow::Movie(row) => row.certification.as_deref(),
            TitleRow::Show(row) => row.certification.as_deref(),
            TitleRow::Album(_) | TitleRow::Artist(_) => None,
        }
    }

    /// Size of all videos or tracks in bytes.
    pub fn size(&self) -> Option<u64> {
        match &self.row {
            TitleRow::Movie(row) => Some(row.size),
            TitleRow::Show(_) => None,
            TitleRow::Album(row) => Some(row.size),
            TitleRow::Artist(row) => Some(row.size),
        }
    }

    pub fn genres(&self) -> &[String] {
        shared!(self, genres)
    }

    pub fn tags(&self) -> &[String] {
        match &self.row {
            TitleRow::Movie(row) => &row.tags,
            TitleRow::Show(row) => &row.tags,
            TitleRow::Album(_) | TitleRow::Artist(_) => &[],
        }
    }

    /// A show is watched when all of its episodes are.
    pub fn is_watched(&self) -> bool {
        match &self.row {
            TitleRow::Movie(row) => row.watched,
            TitleRow::Show(row) => row.episode_count > 0 && row.watched_count >= row.episode_count,
            TitleRow::Album(_) | TitleRow::Artist(_) => false,
        }
    }

    /// The capital letter the title is filed under when sorted `by` its name or artist, `#` for digits and signs.
    pub fn letter(&self, by: Field) -> char {
        let text = if by == Field::Artist { &self.sort_artist } else { &self.sort_text };
        let first = text.chars().next().unwrap_or('#');
        if first.is_ascii_alphabetic() { first.to_ascii_uppercase() } else { '#' }
    }

    pub fn missing_episodes(&self) -> u32 {
        match &self.row {
            TitleRow::Show(row) => row.missing_count,
            _ => 0,
        }
    }

    pub fn has(&self, gap: Gap) -> bool {
        let flagged = |flag| self.attention().contains(&flag);
        match gap {
            Gap::Damaged => flagged(AttentionFlag::DamagedVideo),
            Gap::Episodes => self.missing_episodes() > 0 && self.is_listed(),
            Gap::Match => flagged(AttentionFlag::Unidentified) || flagged(AttentionFlag::NeedsReview),
            Gap::Poster => flagged(AttentionFlag::MissingPoster),
            Gap::Nfo => flagged(AttentionFlag::MissingNfo),
            Gap::Name => self.name_differs && !self.is_gone(),
            Gap::Backdrop => flagged(AttentionFlag::MissingFanart),
            Gap::Tags => flagged(AttentionFlag::IncompleteTags),
        }
    }

    /// The artist of albums by several people, which nobody can look up.
    pub fn is_nobody(&self) -> bool {
        matches!(&self.row, TitleRow::Artist(row) if row.name == VARIOUS_ARTISTS)
    }

    /// Nobody knows what it is, and its name is a guess. Music has its name from the tags.
    pub fn is_unknown(&self) -> bool {
        self.has(Gap::Match) && !self.is_music()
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
