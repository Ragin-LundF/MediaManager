//! Names of NFO, artwork, trailer and subtitle files. Each function returns the names for all servers of the profile,
//! without duplicates. Paths use `/` and are relative to the folder of the movie, set or show.
//!
//! The functions answer for any artwork kind; whether a kind is wanted at all is up to `Profile::artwork`.

mod movies;
mod music;
mod pattern;
mod recognize;
mod sets;
mod tv;

use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, MediaFile, SubtitleTags};
use mm_domain::profile::{MediaServer, Profile};
use mm_parser::find_stacks;

use crate::discs::video_name;
use crate::sanitize;

pub use movies::{MoviePlace, movie_artwork, movie_nfo, movie_trailer};
pub use music::{album_artwork, artist_artwork, reads_music_nfo};
pub use recognize::{ImageOwner, ShowImage, recognize_movie_image, recognize_show_image};
pub use sets::{set_artwork, set_folder, set_nfo};
pub use tv::{
    episode_artwork, episode_nfo, kodi_episode_nfo, number_of_kodi_nfo, season_artwork, season_nfo, show_artwork,
    show_nfo, show_trailer,
};

/// The folder for [`actor_image`]. Its name makes scans leave it out.
pub const ACTORS_FOLDER: &str = ".actors";

/// The image to be stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Image<'a> {
    pub kind: ArtworkKind,
    pub extension: &'a str,
    /// Counts extra backgrounds from 1; other kinds ignore it.
    pub number: u32,
}

/// The image of an actor, relative to the folder of the movie or show: `.actors/Ada_Marlow.jpg`. `None` when no server
/// of the profile reads it (only Kodi does), or the name has nothing a file can be called.
#[must_use]
pub fn actor_image(profile: &Profile, name: &str, extension: &str) -> Option<String> {
    let mut stem = sanitize(name).replace(' ', "_");
    if stem.is_empty() || !profile.servers.contains(&MediaServer::Kodi) {
        return None;
    }
    // Kodi compares the whole name, and a dot does no harm in front of an ending.
    if name.trim_end().ends_with('.') {
        stem.push('.');
    }
    Some(format!("{ACTORS_FOLDER}/{stem}.{}", clean_extension(extension)))
}

/// `<base>.<language>[.forced|.sdh].<extension>`
#[must_use]
pub fn subtitle_name(base: &str, tags: &SubtitleTags, extension: &str) -> String {
    let language = tags.language.iter().map(|language| format!(".{language}"));
    let flags = [(tags.forced, ".forced"), (tags.sdh, ".sdh")];
    let flags = flags.iter().filter(|(is_set, _)| *is_set).map(|(_, flag)| (*flag).to_owned());
    let tags: String = language.chain(flags).collect();
    format!("{base}{tags}.{}", clean_extension(extension))
}

/// The names other files of a movie or episode start with: the video names without extension and without the marker of
/// a part (`cd1`). One for each version. A disc has the name of the folder it lies in.
#[must_use]
pub fn video_bases(files: &[MediaFile]) -> Vec<String> {
    let videos: Vec<&MediaFile> = files.iter().filter(|file| file.role == FileRole::Video && !file.missing).collect();
    versions(&videos).iter().map(|parts| base_of(parts)).collect()
}

/// The versions of a movie: videos, with the parts of a split one together.
#[must_use]
pub fn versions<'a>(videos: &[&'a MediaFile]) -> Vec<Vec<&'a MediaFile>> {
    let mut versions: Vec<Vec<&MediaFile>> = Vec::new();
    for video in videos {
        let same = versions.iter_mut().find(|parts| {
            video.part.is_some()
                && parts[0].part.is_some()
                && parts[0].version == video.version
                && parts.iter().all(|part| part.part != video.part)
        });
        match same {
            Some(parts) => parts.push(video),
            None => versions.push(vec![video]),
        }
    }
    for parts in &mut versions {
        parts.sort_by_key(|part| part.part);
    }
    versions
}

pub(crate) fn base_of(parts: &[&MediaFile]) -> String {
    let names: Vec<String> = parts.iter().map(|part| video_name(&part.path)).collect();
    // The parser cuts known extensions; the names have none any more.
    let files: Vec<String> = names.iter().map(|name| format!("{name}.mkv")).collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    match find_stacks(&files).as_slice() {
        [stack] if stack.members.len() == names.len() => stack.name.clone(),
        _ => names[0].clone(),
    }
}

/// Extensions come from URLs, so they are not trusted.
fn clean_extension(extension: &str) -> String {
    let extension: String = extension.chars().filter(char::is_ascii_alphanumeric).collect();
    let extension = extension.to_ascii_lowercase();
    if extension == "jpeg" { "jpg".to_owned() } else { extension }
}
