//! Artists, albums and their tracks. The tags in the audio files are only ever read.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use time::Date;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::files::MediaFile;
use crate::ids::{AlbumId, ArtistId, LibraryId, RootId, Timestamp, TrackId};
use crate::locks::{LockableField, LockedFields};
use crate::metadata::{ExternalId, Provider, Rating};

/// Artist of an album whose tracks have different ones. Not translated: media servers know it by this name.
pub const VARIOUS_ARTISTS: &str = "Various Artists";

pub const ARTIST_NFO: &str = "artist.nfo";
pub const ALBUM_NFO: &str = "album.nfo";

const ARTICLES: &[&str] = &["the ", "a ", "an ", "der ", "die ", "das "];

/// The same for all spellings of an artist: without case, accents, punctuation and a leading article.
#[must_use]
pub fn artist_key(name: &str) -> String {
    let plain = without_accents(name);
    let plain = plain.trim();
    let without = ARTICLES.iter().find_map(|article| plain.strip_prefix(article)).unwrap_or(plain);
    let letters = letters_of(without);
    // "!!!" is a band.
    if letters.is_empty() { name.trim().nfc().collect::<String>().to_lowercase() } else { letters }
}

/// Whether a folder is one disc of an album by its name, such as `Long Night CD2 [Bonus]`. `2CD` is a whole album.
#[must_use]
pub fn names_a_disc(folder: &str) -> bool {
    let name = folder.to_lowercase();
    ["cd", "disc", "disk"].iter().any(|word| {
        name.match_indices(word).any(|(start, _)| {
            let number = name[start + word.len()..].trim_start_matches([' ', '.', '_', '-', '#']);
            let digits = number.chars().take_while(char::is_ascii_digit).count();
            (1..=2).contains(&digits) && !name[..start].ends_with(char::is_alphanumeric)
        })
    })
}

/// A name without case, accents and punctuation.
#[must_use]
pub fn letters_of(name: &str) -> String {
    without_accents(name).chars().filter(|character| character.is_alphanumeric()).collect()
}

fn without_accents(name: &str) -> String {
    let plain: String = name.nfd().filter(|character| !is_combining_mark(*character)).collect();
    plain.to_lowercase()
}

/// Files with the names of the tracks in them, which nobody corrects: playlists, cue sheets and checksums.
const LISTS: &[&str] = &["cue", "m3u", "m3u8", "pls", "xspf", "wpl", "sfv", "md5", "par2"];

#[must_use]
pub fn is_list(file_name: &str) -> bool {
    file_name.rsplit_once('.').is_some_and(|(_, ending)| LISTS.iter().any(|list| list.eq_ignore_ascii_case(ending)))
}

/// Whether a folder has the name of the artist: only there do media servers look for their files.
#[must_use]
pub fn is_folder_of(folder: &Path, artist: &str) -> bool {
    let Some(name) = folder.file_name().map(|name| name.to_string_lossy()) else { return false };
    let artist_has = |name: &str| artist_key(name) == artist_key(artist);
    // "Foxes, The" is how a template sorts "The Foxes".
    let sorted = || name.rsplit_once(", ").is_some_and(|(rest, article)| artist_has(&format!("{article} {rest}")));
    artist != VARIOUS_ARTISTS && (artist_has(&name) || sorted())
}

/// Names of a cover without extension, the one a media server prefers first.
pub const COVERS: &[&str] = &["folder", "poster", "cover", "jacket", "default", "albumart"];

/// Place of a cover among several in one folder; the lowest wins.
#[must_use]
pub fn cover_rank(file_name: &str) -> usize {
    let stem = file_name.rsplit_once('.').map_or(file_name, |(stem, _)| stem);
    COVERS.iter().position(|cover| cover.eq_ignore_ascii_case(stem)).unwrap_or(COVERS.len())
}

/// Whether the ids say that it is another album than before. The release group decides where both have one. Editions and
/// artists have ids of their own, which change without another album.
#[must_use]
pub fn has_other_album_id(before: &[ExternalId], now: &[ExternalId]) -> bool {
    has_other_id(before, now, &Provider::MusicBrainzReleaseGroup, is_album)
}

/// Whether the ids say that it is another artist than before.
#[must_use]
pub fn has_other_artist_id(before: &[ExternalId], now: &[ExternalId]) -> bool {
    has_other_id(before, now, &Provider::MusicBrainzArtist, Provider::is_artist)
}

fn is_album(provider: &Provider) -> bool {
    !provider.is_artist() && !matches!(provider, Provider::MusicBrainzAlbum | Provider::DiscogsRelease)
}

fn has_other_id(
    before: &[ExternalId],
    now: &[ExternalId],
    main: &Provider,
    counts: impl Fn(&Provider) -> bool,
) -> bool {
    let of = |ids: &[ExternalId], provider: &Provider| ids.iter().find(|id| id.provider == *provider).cloned();
    if let (Some(before), Some(now)) = (of(before, main), of(now, main)) {
        return before != now;
    }
    let is_other = |new: &ExternalId| of(before, &new.provider).is_some_and(|old| old != *new);
    now.iter().any(|new| counts(&new.provider) && is_other(new))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Artist {
    pub id: ArtistId,
    pub library_id: LibraryId,
    /// Its own folder, relative to the root. Without one there is no place for `artist.nfo` and images.
    pub home: Option<(RootId, PathBuf)>,
    pub metadata: ArtistMetadata,
    pub locked: LockedFields,
    pub added: Timestamp,
    pub files: Vec<MediaFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtistMetadata {
    pub name: String,
    pub sort_name: Option<String>,
    pub biography: Option<String>,
    /// As text: sources give a year, a date or words.
    pub formed: Option<String>,
    pub disbanded: Option<String>,
    pub genres: Vec<String>,
    pub styles: Vec<String>,
    pub ids: Vec<ExternalId>,
}

impl ArtistMetadata {
    pub fn merge(&mut self, incoming: Self, locked: &LockedFields) {
        let merge = locked.merging_other(has_other_artist_id(&self.ids, &incoming.ids));
        merge.title(&mut self.name, incoming.name);
        merge.value(LockableField::SortTitle, &mut self.sort_name, incoming.sort_name);
        merge.value(LockableField::Plot, &mut self.biography, incoming.biography);
        merge.value(LockableField::ReleaseDate, &mut self.formed, incoming.formed);
        merge.value(LockableField::ReleaseDate, &mut self.disbanded, incoming.disbanded);
        merge.list(LockableField::Genres, &mut self.genres, incoming.genres);
        merge.tags(&mut self.styles, incoming.styles);
        merge.ids(&mut self.ids, incoming.ids);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Album {
    pub id: AlbumId,
    pub library_id: LibraryId,
    pub artist_id: ArtistId,
    pub root_id: RootId,
    /// Relative to the root. Disc folders lie in it.
    pub folder: PathBuf,
    pub metadata: AlbumMetadata,
    pub locked: LockedFields,
    pub tag_problems: Vec<TagProblem>,
    pub added: Timestamp,
    /// NFO, images and the like; the audio files belong to the tracks.
    pub files: Vec<MediaFile>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AlbumMetadata {
    pub title: String,
    pub sort_title: Option<String>,
    pub year: Option<u16>,
    pub release_date: Option<Date>,
    pub genres: Vec<String>,
    pub styles: Vec<String>,
    /// NFO files call them studios.
    pub labels: Vec<String>,
    pub review: Option<String>,
    pub ratings: Vec<Rating>,
    pub ids: Vec<ExternalId>,
}

impl AlbumMetadata {
    pub fn merge(&mut self, incoming: Self, locked: &LockedFields) {
        let merge = locked.merging_other(has_other_album_id(&self.ids, &incoming.ids));
        merge.title(&mut self.title, incoming.title);
        merge.value(LockableField::SortTitle, &mut self.sort_title, incoming.sort_title);
        merge.value(LockableField::ReleaseDate, &mut self.year, incoming.year);
        merge.value(LockableField::ReleaseDate, &mut self.release_date, incoming.release_date);
        merge.list(LockableField::Genres, &mut self.genres, incoming.genres);
        merge.tags(&mut self.styles, incoming.styles);
        merge.list(LockableField::Studios, &mut self.labels, incoming.labels);
        merge.value(LockableField::Plot, &mut self.review, incoming.review);
        merge.ratings(&mut self.ratings, incoming.ratings);
        merge.ids(&mut self.ids, incoming.ids);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub id: TrackId,
    /// `None` for a loose file in a folder that is no album.
    pub album_id: Option<AlbumId>,
    pub root_id: RootId,
    /// `None` if neither the tags nor the names tell it; an album with one disc needs none.
    pub disc: Option<u32>,
    pub number: Option<u32>,
    /// The file name if the tags have none.
    pub title: String,
    pub tags: TrackTags,
    /// `None` if the file is damaged or of a type that cannot be read.
    pub audio: Option<AudioFormat>,
    /// The audio file and its lyrics.
    pub files: Vec<MediaFile>,
}

/// The tags as they are in the file, to tell what they lack.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub disc: Option<u32>,
    pub number: Option<u32>,
    pub year: Option<u16>,
    pub genres: Vec<String>,
    pub label: Option<String>,
    /// `MusicBrainz` ids of the album, its release group and the album artist.
    pub ids: Vec<ExternalId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioFormat {
    /// For display: "FLAC", "MP3".
    pub name: String,
    pub lossless: bool,
    pub duration_seconds: u32,
    /// Of the audio alone, in kbit/s.
    pub bitrate: Option<u32>,
    /// In Hz.
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
}

/// What the tags of an album lack. A media server reads nothing else, so only a tag editor can cure it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TagProblem {
    /// Neither tags nor names tell the disc of a track, and it matters: numbers are there twice, or others have a disc.
    DiscUnknown,
    /// The discs are known from folders or album names only.
    DiscNotInTags,
    /// Two tracks of one known disc share a number.
    SameNumber,
    TrackNumber,
    AlbumName,
    /// Without an album artist and with several artists, the album is one of [`VARIOUS_ARTISTS`].
    AlbumArtist,
    /// The folder holds tracks of several albums.
    SeveralAlbums,
    /// A file is damaged or of a type whose tags cannot be read.
    Unreadable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings_of_an_artist_are_one() {
        assert_eq!(artist_key("The Møtley Crüe"), artist_key("Møtley Crue"));
        assert_eq!(artist_key("AC/DC"), artist_key("acdc"));
        assert_eq!(artist_key("The The"), "the");
        assert_eq!(artist_key("The"), "the");
        assert_ne!(artist_key("!!!"), artist_key("???"));
        assert!(!is_folder_of(Path::new("Mix/Various Artists"), VARIOUS_ARTISTS));
        // As the template for sortable names writes it.
        assert!(is_folder_of(Path::new("Mix/Foxes, The"), "The Foxes"));
        assert!(is_folder_of(Path::new("Mix/Foxes, Les"), "Les Foxes"));
        assert!(is_folder_of(Path::new("Mix/Tyler, The Creator"), "Tyler, The Creator"));
        assert!(!is_folder_of(Path::new("Mix/Foxes, The"), "The Bears"));
    }

    #[test]
    fn only_the_id_of_the_album_itself_tells_that_it_is_another_one() {
        use Provider::{AudioDbAlbum, MusicBrainzAlbum, MusicBrainzArtist, MusicBrainzReleaseGroup};
        let ids = |ids: &[(Provider, &str)]| -> Vec<ExternalId> {
            ids.iter()
                .map(|(provider, id)| ExternalId { provider: provider.clone(), value: (*id).to_owned() })
                .collect()
        };
        let before = ids(&[(MusicBrainzReleaseGroup, "g"), (MusicBrainzAlbum, "r"), (AudioDbAlbum, "1")]);
        let same = ids(&[(MusicBrainzReleaseGroup, "g"), (MusicBrainzAlbum, "s"), (AudioDbAlbum, "2")]);
        assert!(!has_other_album_id(&before, &same));
        assert!(has_other_album_id(&before, &ids(&[(MusicBrainzReleaseGroup, "h"), (AudioDbAlbum, "1")])));
        assert!(has_other_album_id(&before, &ids(&[(AudioDbAlbum, "2")])), "nothing better is known");
        assert!(!has_other_album_id(&ids(&[(MusicBrainzArtist, "a")]), &ids(&[(MusicBrainzArtist, "b")])));
        assert!(has_other_artist_id(&ids(&[(MusicBrainzArtist, "a")]), &ids(&[(MusicBrainzArtist, "b")])));

        let mut album = AlbumMetadata { review: Some("Mine.".to_owned()), ids: before, ..AlbumMetadata::default() };
        album.merge(AlbumMetadata { ids: same, ..AlbumMetadata::default() }, &LockedFields::default());
        assert_eq!(album.review.as_deref(), Some("Mine."));
    }

    #[test]
    fn a_folder_can_be_one_disc() {
        for name in ["Horror Show CD1", "Horror Show CD2 [Bonus Disc]", "Beast (CD2)", "Line-1994-Disc 1", "CD 1"] {
            assert!(names_a_disc(name), "{name}");
        }
        for name in ["Beast (2CD)", "Demon Kiss (3 CD)", "Discord 2", "ACDC 1", "Disc 1999", "Bonus CD"] {
            assert!(!names_a_disc(name), "{name}");
        }
    }
}
