//! What a file is for: video, trailer, extra, artwork and so on.

use std::sync::LazyLock;

use mm_domain::files::FileRole;
use mm_domain::library::LibraryKind;
use regex::Regex;

use crate::extensions::{self, FileType};
use crate::text::{path_parts, pattern};
use crate::{artwork, music, subtitles};

const EXTRAS_FOLDERS: &[&str] = &[
    "extra",
    "extras",
    "behind the scenes",
    "behindthescenes",
    "deleted scenes",
    "deletedscenes",
    "deleted",
    "featurette",
    "featurettes",
    "interview",
    "interviews",
    "scene",
    "scenes",
    "short",
    "shorts",
    "clips",
    "other",
    "others",
    "bloopers",
    "backdrops",
    "trickplay",
];

/// Everyday words need the dash of the media servers, else "The.Big.Short" would be an extra.
static EXTRA_NAME: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?i)(?:[-_. ](?:behindthescenes|deletedscene|featurette|bloopers|extras)",
        r"|[^ ][-_](?:extra|deleted|interview|scene|clip|short|other))[0-9]*$",
    ))
});
static TRAILER_NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)(?:^(?:movie-)?|[-_. ])trailer[0-9]*$"));
static SAMPLE_NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)(?:^|[-_. ])sample$"));

/// The role of a file. `path` is relative to the folder of its movie or show, so that a movie called "Other" is not
/// taken for a folder with extras.
///
/// An image with the very name of a video is [`FileRole::Other`]; whoever knows the videos decides what it is (poster
/// of a movie, still of an episode).
#[must_use]
pub fn classify(path: &str, library: LibraryKind) -> FileRole {
    let mut folders: Vec<&str> = path_parts(path).collect();
    let file_name = folders.pop().unwrap_or_default();
    if library == LibraryKind::Music {
        return music::classify(file_name);
    }
    let (stem, file_type) = extensions::split(file_name);
    let is_in =
        |names: &[&str]| folders.iter().any(|folder| names.iter().any(|name| folder.eq_ignore_ascii_case(name)));

    if is_theme(stem, file_type, is_in(&["theme-music"])) {
        return FileRole::Theme;
    }
    if is_in(EXTRAS_FOLDERS) || EXTRA_NAME.is_match(stem) {
        return FileRole::Extra;
    }
    match file_type {
        Some(FileType::Nfo) => FileRole::Nfo,
        Some(FileType::Audio) => FileRole::Audio,
        Some(FileType::Subtitle) => FileRole::Subtitle(subtitles::tags_of(stem)),
        Some(FileType::Image) => {
            artwork::kind_of(stem, folders.last().copied(), library).map_or(FileRole::Other, FileRole::Artwork)
        }
        Some(FileType::Video) if is_in(&["trailer", "trailers"]) || TRAILER_NAME.is_match(stem) => FileRole::Trailer,
        Some(FileType::Video) if is_in(&["sample", "samples"]) || SAMPLE_NAME.is_match(stem) => FileRole::Sample,
        Some(FileType::Video) => FileRole::Video,
        None => FileRole::Other,
    }
}

fn is_theme(stem: &str, file_type: Option<FileType>, is_in_theme_folder: bool) -> bool {
    let stem = stem.to_ascii_lowercase();
    let has_theme_name = stem == "theme" || stem.ends_with("-theme");
    match file_type {
        Some(FileType::Audio) => is_in_theme_folder || has_theme_name,
        Some(FileType::Video) => has_theme_name,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use mm_domain::artwork::ArtworkKind;
    use mm_domain::files::SubtitleTags;

    use super::*;

    fn assert_roles(library: LibraryKind, cases: &[(&str, FileRole)]) {
        for (path, expected) in cases {
            assert_eq!(classify(path, library), *expected, "{path}");
        }
    }

    #[test]
    fn files_of_movies() {
        let german = SubtitleTags { language: Some("de".to_owned()), ..SubtitleTags::default() };
        assert_roles(
            LibraryKind::Movies,
            &[
                ("Heat (1995).mkv", FileRole::Video),
                ("Die.Welle.2008.German.1080p.BluRay.x264-RSG-sample.mkv", FileRole::Sample),
                ("Sample/rsg-welle.mkv", FileRole::Sample),
                ("Up (2009)-trailer.mp4", FileRole::Trailer),
                ("movie-trailer.mp4", FileRole::Trailer),
                ("trailers/teaser 1.mp4", FileRole::Trailer),
                ("theme.mp3", FileRole::Theme),
                ("theme-music/song.flac", FileRole::Theme),
                ("Heat-commentary.ac3", FileRole::Audio),
                ("Behind The Scenes/on set.mkv", FileRole::Extra),
                ("Extras/poster.jpg", FileRole::Extra),
                ("Heat-interview2.mkv", FileRole::Extra),
                ("Heat.featurette.mkv", FileRole::Extra),
                ("The.Big.Short.mkv", FileRole::Video),
                ("Heat (1995).nfo", FileRole::Nfo),
                ("Subs/German.srt", FileRole::Subtitle(german)),
                ("notes.txt", FileRole::Other),
                ("", FileRole::Other),
            ],
        );
    }

    #[test]
    fn artwork_of_movies() {
        assert_roles(
            LibraryKind::Movies,
            &[
                ("Heat (1995)-poster.jpg", FileRole::Artwork(ArtworkKind::Poster)),
                ("folder.jpg", FileRole::Artwork(ArtworkKind::Poster)),
                ("heat.fanart.jpg", FileRole::Artwork(ArtworkKind::Fanart)),
                ("backdrop.JPG", FileRole::Artwork(ArtworkKind::Fanart)),
                ("backdrop3.jpg", FileRole::Artwork(ArtworkKind::Extrafanart)),
                ("extrafanart/fanart1.jpg", FileRole::Artwork(ArtworkKind::Extrafanart)),
                ("heat-thumb.jpg", FileRole::Artwork(ArtworkKind::Landscape)),
                ("logo.png", FileRole::Artwork(ArtworkKind::Clearlogo)),
                ("cdart.png", FileRole::Artwork(ArtworkKind::Disc)),
                ("backgroundSquare.jpg", FileRole::Artwork(ArtworkKind::Squareart)),
                ("movieset-poster.jpg", FileRole::Other),
                ("Heat (1995).jpg", FileRole::Other),
            ],
        );
    }

    #[test]
    fn artwork_of_shows() {
        assert_roles(
            LibraryKind::Tv,
            &[
                ("season01-poster.jpg", FileRole::Artwork(ArtworkKind::Poster)),
                ("Season 1/Season01.jpg", FileRole::Artwork(ArtworkKind::Poster)),
                ("season-specials-banner.jpg", FileRole::Artwork(ArtworkKind::Banner)),
                ("characterart.png", FileRole::Artwork(ArtworkKind::Characterart)),
                ("thumb.jpg", FileRole::Artwork(ArtworkKind::Landscape)),
                ("Season 1/Dark - S01E01-thumb.jpg", FileRole::Artwork(ArtworkKind::Thumb)),
            ],
        );
    }
}
