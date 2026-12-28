//! The way back: what an image on disk is. Builds on the parser and adds what only the item knows: its videos, its
//! season folders and the names the user set.

use std::path::Path;

use mm_domain::artwork::ArtworkKind;
use mm_domain::files::FileRole;
use mm_domain::library::LibraryKind;
use mm_domain::profile::Profile;
use mm_parser::{artwork_season, classify, season_folder};

use super::pattern::{BASE, own_patterns, without_base};
use crate::discs::{home_of, video_name};
use crate::paths::{fold, split_extension, strip_base};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageOwner {
    Show,
    /// Number of the season, 0 for the specials.
    Season(u32),
    /// Index in the given list of videos.
    Episode(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShowImage {
    pub kind: ArtworkKind,
    pub owner: ImageOwner,
}

/// Kind of an image of a movie. `path` is relative to the movie folder, `bases` are the names of its videos (see
/// [`super::video_bases`]).
#[must_use]
pub fn recognize_movie_image(profile: &Profile, path: &str, bases: &[String]) -> Option<ArtworkKind> {
    let (folder, stem) = image_name(path)?;
    match classify(path, LibraryKind::Movies) {
        FileRole::Artwork(kind) => Some(kind),
        FileRole::Other if folder.is_empty() => {
            // A user name counts before the plain video name, which stands for a poster.
            let with_base = |base: &String| own_kind(profile, stem, |pattern| pattern.replace(BASE, base));
            let own = bases.iter().find_map(with_base).or_else(|| own_kind(profile, stem, without_base));
            let is_video_name = || bases.iter().any(|base| fold(base) == fold(stem));
            own.or_else(|| is_video_name().then_some(ArtworkKind::Poster))
        }
        _ => None,
    }
}

/// Kind and owner of an image of a show. All paths are relative to the show folder; `videos` are those of all episodes.
#[must_use]
pub fn recognize_show_image(profile: &Profile, path: &str, videos: &[&str]) -> Option<ShowImage> {
    let (folder, stem) = image_name(path)?;
    // An image for all seasons belongs to none of them.
    if fold(stem).starts_with("season-all") {
        return None;
    }
    let kind = match classify(path, LibraryKind::Tv) {
        FileRole::Artwork(kind) => Some(kind),
        FileRole::Other => None,
        _ => return None,
    };
    if let Some((index, rest)) = video_of(folder, stem, videos) {
        let kind = if rest.is_empty() { Some(ArtworkKind::Thumb) } else { kind };
        let kind =
            kind.or_else(|| own_kind(profile, stem, |pattern| pattern.replace(BASE, &stem[..stem.len() - rest.len()])));
        return Some(ShowImage { kind: kind?, owner: ImageOwner::Episode(index) });
    }
    let kind = kind.or_else(|| own_kind(profile, stem, str::to_owned))?;
    let owner = if let Some(season) = artwork_season(stem) {
        ImageOwner::Season(season)
    } else if folder.is_empty() || kind == ArtworkKind::Extrafanart {
        ImageOwner::Show
    } else {
        ImageOwner::Season(season_folder(folder.rsplit('/').next()?)?)
    };
    Some(ShowImage { kind, owner })
}

/// Folder and name without extension; `None` for other files.
fn image_name(path: &str) -> Option<(&str, &str)> {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let (stem, extension) = split_extension(name);
    let is_image =
        ["jpg", "jpeg", "png", "webp", "tbn", "gif", "bmp"].iter().any(|known| extension.eq_ignore_ascii_case(known));
    is_image.then_some((folder, stem))
}

/// The kind with a name of the user that fits; `name_of` makes the name from the pattern.
fn own_kind(profile: &Profile, stem: &str, name_of: impl Fn(&str) -> String) -> Option<ArtworkKind> {
    let stem = fold(stem);
    let is_name = |pattern: &String| {
        // Extra backgrounds end with their number.
        let name = fold(&name_of(pattern));
        name == stem || (!name.is_empty() && name == stem.trim_end_matches(|digit: char| digit.is_ascii_digit()))
    };
    profile.artwork_names.keys().copied().find(|kind| own_patterns(profile, *kind).iter().any(is_name))
}

/// The video with the longest name the image starts with, next to it or above its `metadata` folder.
fn video_of<'a>(folder: &str, stem: &'a str, videos: &[&str]) -> Option<(usize, &'a str)> {
    let folder = Path::new(folder);
    let folder = if folder.file_name().is_some_and(|name| name == "metadata") { folder.parent()? } else { folder };
    let candidates = videos.iter().enumerate().filter_map(|(index, video)| {
        let video = Path::new(video);
        let video_folder = home_of(video).or(video.parent())?;
        (video_folder == folder).then(|| Some((index, strip_base(stem, &video_name(video))?)))?
    });
    candidates.min_by_key(|(_, rest)| rest.len())
}
