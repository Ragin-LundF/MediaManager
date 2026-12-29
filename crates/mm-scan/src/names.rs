//! Rules on names that need no other file: what to ignore, markers of parts, comparing.

use std::borrow::Cow;
use std::sync::LazyLock;

use mm_domain::artwork::ArtworkKind;
use mm_domain::files::FileRole;
use mm_domain::library::LibraryKind;
use mm_domain::music::is_list;
use mm_parser::classify;
use regex::Regex;
use unicode_normalization::{UnicodeNormalization, is_nfc};

const IGNORED: &[&str] = &[
    "$recycle.bin",
    "#recycle",
    "recycler",
    "system volume information",
    "certificate",
    "adv_obj",
    "plex versions",
    "lost.dir",
    "thumbs.db",
];
/// Films whose names look like hidden or system folders.
const TITLES: &[&str] = &[".45", "@buelos"];
const IGNORE_MARKERS: &[&str] = &[".tmmignore", "tmmignore", ".nomedia", ".mmignore"];

/// The last marker of a name decides: "Harry Potter Teil 2 CD1" is a part of "Teil 2".
static LAST_MARKER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?i)^(.*)[ _.\-(](?:(cd|dvd|dis[ck])|(part|pt|teil))[ _.-]?(?:[1-9][0-9]?|[a-d])(?:[ )_.-]|$)")
});
/// What tells "Dune - Part One" from "Dune - Part Two", also behind the year, where the title does not show it.
static PART_WORD: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?i)(?:^|[ _.\-(\[])(?:part|pt|teil|vol|volume|chapter|kapitel|episode|folge)[ _.-]*([a-z0-9]+)",
        r"|([0-9]+) ?of ?[0-9]+|[-_ ]([a-d])$",
    ))
});
/// Titles of files that take their name from the folder: `movie.mkv`, `title_t00.mkv`, `video1.mkv`, `abc.mkv`.
static SAYS_NOTHING: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"^(?:.{0,3}|(?:main)?(?:movie|film|video|title|titel|feature|unknown|untitled|[a-z]?)t?[0-9]*)$")
});
/// `A`, `2010`, `1990s`, `2000-2009`
static GROUPING: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^(?:.|0-9|(?:19|20)[0-9]{2}s?|(?:19|20)[0-9]{2} ?- ?(?:19|20)[0-9]{2})$"));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    /// `CD1`, `Disc 1`, `DVD1`: always a part.
    Disc,
    /// `Part 1`, `Teil 1`, `-a`: a part or a film of its own.
    Unclear,
}

pub fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("the pattern is valid")
}

/// Whether the scan of a library leaves out a file with this name.
#[must_use]
pub fn is_ignored_in(name: &str, library: LibraryKind) -> bool {
    // "...And So On" is an album.
    let is_title = || name.starts_with("..") && name.contains(|character| character != '.');
    is_ignored(name) && !(library == LibraryKind::Music && is_title())
}

/// Hidden files and those of the system.
#[must_use]
pub fn is_ignored(name: &str) -> bool {
    if TITLES.iter().any(|title| starts_with_title(name, title)) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    name.starts_with('.') || IGNORED.contains(&lower.as_str())
}

#[must_use]
pub fn is_ignored_folder_in(name: &str, library: LibraryKind) -> bool {
    is_ignored_folder(name) && (name.starts_with('@') || is_ignored_in(name, library))
}

/// Folders of NAS systems (`@eaDir`, `@Recycle`) as well.
#[must_use]
pub fn is_ignored_folder(name: &str) -> bool {
    is_ignored(name) || name.starts_with('@') && !starts_with_title(name, "@buelos")
}

fn starts_with_title(name: &str, title: &str) -> bool {
    name.get(..title.len()).is_some_and(|start| start.eq_ignore_ascii_case(title))
        && !name[title.len()..].starts_with(char::is_alphanumeric)
}

#[must_use]
pub fn is_ignore_marker(name: &str) -> bool {
    IGNORE_MARKERS.contains(&name)
}

/// Whether a scan has a use for a file of this type. It also keeps the others in the folder of a title, but only to know
/// that they are there.
#[must_use]
pub fn is_useful(name: &str, library: LibraryKind) -> bool {
    // Lyrics, and lists with the names of the tracks.
    let is_text = || library == LibraryKind::Music && (name.to_ascii_lowercase().ends_with(".txt") || is_list(name));
    is_ignore_marker(name) || role_of_type(name, "poster", library) != FileRole::Other || is_text()
}

/// Accents composed: macOS returns them decomposed on some volumes.
pub fn composed(text: &str) -> Cow<'_, str> {
    if is_nfc(text) { Cow::Borrowed(text) } else { Cow::Owned(text.nfc().collect()) }
}

/// For comparing names without regard to case and spelling of accents.
pub fn folded(text: &str) -> String {
    composed(text).to_lowercase()
}

/// Letters and digits of a title.
pub fn title_key(title: &str) -> String {
    folded(title).chars().filter(|character| character.is_alphanumeric()).collect()
}

/// A file name without its extension.
#[must_use]
pub fn stem(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    }
}

/// Name without the last disc marker and what follows it.
#[must_use]
pub fn before_marker(name: &str) -> Option<&str> {
    Some(LAST_MARKER.captures(name)?.get(1)?.as_str().trim_end_matches([' ', '_', '.', '-', '(']))
}

#[must_use]
pub fn marker_kind(name: &str) -> Marker {
    let is_disc = LAST_MARKER.captures(name).is_some_and(|captures| captures.get(2).is_some());
    if is_disc { Marker::Disc } else { Marker::Unclear }
}

/// The parser knows "Part 1" but not "Teil 1" as a marker.
pub fn with_english_marker(name: &str) -> Cow<'_, str> {
    match LAST_MARKER.captures(name).and_then(|captures| captures.get(3)) {
        Some(word) if word.as_str().eq_ignore_ascii_case("teil") => {
            Cow::Owned(format!("{}part{}", &name[..word.start()], &name[word.end()..]))
        }
        _ => Cow::Borrowed(name),
    }
}

/// Number or word that tells the parts of a film series apart.
#[must_use]
pub fn part_word(name: &str) -> Option<String> {
    let captures = PART_WORD.captures(name)?;
    captures.iter().skip(1).flatten().next().map(|word| word.as_str().to_lowercase())
}

#[must_use]
pub fn is_grouping_folder(name: &str) -> bool {
    GROUPING.is_match(name)
}

/// `title`: a [`title_key`].
pub fn says_nothing(title: &str) -> bool {
    SAYS_NOTHING.is_match(title)
}

fn role_of_type(name: &str, probe: &str, library: LibraryKind) -> FileRole {
    let extension = name.rsplit('.').next().unwrap_or_default();
    classify(&format!("{probe}.{extension}"), library)
}

pub fn is_video(name: &str) -> bool {
    role_of_type(name, "x", LibraryKind::Movies) == FileRole::Video
}

pub fn is_image(name: &str) -> bool {
    role_of_type(name, "poster", LibraryKind::Movies) == FileRole::Artwork(ArtworkKind::Poster)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_files_are_ignored_but_not_films_that_look_like_them() {
        for name in [".DS_Store", "._Heat.mkv", "Thumbs.db", "$RECYCLE.BIN", ".hidden.mkv", ".450"] {
            assert!(is_ignored(name), "{name}");
        }
        for name in [".45", ".45.mp4", ".45 (2006)", "@buelos", "Heat (1995)"] {
            assert!(!is_ignored(name) && !is_ignored_folder(name), "{name}");
        }
        assert!(is_ignored_folder("@eaDir"));

        assert!(is_ignored("...And So On") && is_ignored_folder_in("..", LibraryKind::Music));
        assert!(!is_ignored_folder_in("...And So On", LibraryKind::Music));
        for name in ["._1.mp3", ".DS_Store", "@eaDir", "...", "#recycle"] {
            assert!(is_ignored_folder_in(name, LibraryKind::Music), "{name}");
        }
    }

    #[test]
    fn the_last_marker_counts() {
        assert_eq!(marker_kind("Harry Potter Teil 2 CD1"), Marker::Disc);
        assert_eq!(with_english_marker("Harry Potter Teil 2 CD1"), "Harry Potter Teil 2 CD1");
        assert_eq!(marker_kind("Kill Bill - Teil 1"), Marker::Unclear);
        assert_eq!(with_english_marker("Kill Bill - Teil 1"), "Kill Bill - part 1");
        assert_eq!(before_marker("Show S01E02.cd1"), Some("Show S01E02"));
    }
}
