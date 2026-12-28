//! Decides which videos of one folder are the same movie: parts, versions or different films.
//!
//! When unsure they stay apart: merging two films loses one of them, splitting one film only shows it twice.

use std::collections::HashMap;

use mm_domain::parsed::ParsedName;
use mm_domain::release::Resolution;
use mm_parser::{find_stacks, parse_movie};

use crate::folders::{Disc, File, Folder};
use crate::names::{self, Marker};

/// The videos of one movie.
pub struct Movie<'a> {
    /// Names the files next to the videos may start with.
    pub bases: Vec<String>,
    pub videos: Vec<Video<'a>>,
    /// Name to parse together with the folder name.
    pub name: String,
    /// Read from the video alone.
    pub parsed: ParsedName,
}

pub struct Video<'a> {
    pub file: &'a File,
    pub part: Option<u8>,
    pub version: Option<String>,
}

/// A video or a stack of parts.
struct Unit<'a> {
    name: String,
    videos: Vec<(&'a File, Option<u8>)>,
}

/// `is_alone`: there are no other movies below the folder.
pub fn group_videos<'a>(folder: &Folder, videos: &[&'a File], is_alone: bool, bad_words: &[String]) -> Vec<Movie<'a>> {
    let own_name = (!folder.is_root()).then(|| parse_movie(None, &folder.name, bad_words));
    let mut movies: Vec<Movie> = Vec::new();
    let mut indexes = HashMap::new();
    for unit in units(videos, own_name.as_ref().filter(|_| is_alone), bad_words) {
        let is_disc = unit.videos[0].0.disc == Disc::Main;
        let mut parsed = match &own_name {
            Some(own_name) if is_disc => own_name.clone(),
            _ => parse_movie(None, &unit.name, bad_words),
        };
        let key = match &own_name {
            Some(own_name) if is_disc || is_version_of(folder, own_name, &unit.name) => movie_key(own_name, None),
            _ => movie_key(&parsed, own_name.as_ref()),
        };
        let version = version_label(&parsed);
        let single_part = parsed.part.take();
        let index = *indexes.entry((key, names::part_word(names::stem(&unit.name)))).or_insert_with(|| {
            let name = unit.name.clone();
            movies.push(Movie { bases: Vec::new(), videos: Vec::new(), name, parsed });
            movies.len() - 1
        });
        let movie = &mut movies[index];
        movie.bases.extend(unit.videos.iter().map(|(file, _)| names::stem(&file.name).to_owned()));
        if unit.videos.len() > 1 {
            movie.bases.push(unit.name);
        }
        movie.videos.extend(unit.videos.into_iter().map(|(file, part)| Video {
            file,
            part: part.or(single_part),
            version: version.clone(),
        }));
    }
    for movie in &mut movies {
        // A marker or label says nothing without a second video.
        if let [video] = &mut movie.videos[..] {
            (video.part, video.version) = (None, None);
        }
    }
    movies
}

/// `own_name`: name of a folder that holds nothing but the videos.
fn units<'a>(videos: &[&'a File], own_name: Option<&ParsedName>, bad_words: &[String]) -> Vec<Unit<'a>> {
    let file_names: Vec<_> =
        videos.iter().map(|file| names::with_english_marker(names::stem(&file.name)).into_owned()).collect();
    // The parser cuts known extensions; the names have none any more.
    let stack_names: Vec<_> = file_names.iter().map(|name| format!("{name}.mkv")).collect();
    let stack_names: Vec<_> = stack_names.iter().map(String::as_str).collect();
    let mut is_stacked = vec![false; videos.len()];
    let mut units = Vec::new();
    for stack in find_stacks(&stack_names) {
        let is_whole_folder = || {
            let title = parse_movie(None, &stack.name, bad_words).title;
            stack.members.len() == videos.len()
                && own_name.is_some_and(|own| names::title_key(&own.title) == names::title_key(&title))
        };
        let members = stack.members.iter().map(|(index, part)| (file_names[*index].as_str(), *part));
        if !are_discs(members) && !is_whole_folder() {
            continue;
        }
        for (index, _) in &stack.members {
            is_stacked[*index] = true;
        }
        let videos = stack.members.iter().map(|(index, part)| (videos[*index], Some(*part))).collect();
        units.push(Unit { name: stack.name, videos });
    }
    let single = videos.iter().zip(is_stacked).filter(|(_, is_stacked)| !is_stacked);
    units.extend(single.map(|(file, _)| Unit { name: file.name.clone(), videos: vec![(*file, None)] }));
    units
}

/// Whether the names of a stack have markers that can only mean parts. DVD5 and DVD9 are disc sizes.
pub fn are_discs<'a>(mut members: impl Iterator<Item = (&'a str, u8)>) -> bool {
    let is_numbered_dvd = |name: &str| ["dvd5", "dvd9"].iter().any(|size| name.to_ascii_lowercase().contains(size));
    members.all(|(name, part)| {
        names::marker_kind(name) == Marker::Disc && !(matches!(part, 5 | 9) && is_numbered_dvd(name))
    })
}

/// Same title and year are the same movie. A video without year next to its folder's title is from the folder's year.
fn movie_key(parsed: &ParsedName, folder: Option<&ParsedName>) -> (String, Option<u16>) {
    let title = names::title_key(&parsed.title);
    let folder_year = || folder.filter(|folder| names::title_key(&folder.title) == title)?.year;
    let year = parsed.year.or_else(folder_year);
    (title, year)
}

/// `Heat (1995)/Heat (1995) - Anything.mkv`. Without a year the folder may as well be a series of films.
fn is_version_of(folder: &Folder, own_name: &ParsedName, file_name: &str) -> bool {
    let name = names::folded(names::stem(file_name));
    own_name.year.is_some()
        && name
            .strip_prefix(&names::folded(&folder.name))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(" - ") || rest.trim_start().starts_with(['[', '{']))
}

/// What the name says about a version: its label, or else the edition or the resolution.
#[must_use]
pub fn version_label(parsed: &ParsedName) -> Option<String> {
    let edition = || parsed.edition.as_ref().map(|edition| edition.as_str().to_owned());
    let resolution = || {
        let text = match parsed.resolution? {
            Resolution::Sd => "SD",
            Resolution::P576 => "576p",
            Resolution::P720 => "720p",
            Resolution::P1080 => "1080p",
            Resolution::P1440 => "1440p",
            Resolution::P2160 => "2160p",
            Resolution::P4320 => "4320p",
        };
        Some(text.to_owned())
    };
    parsed.version.clone().or_else(edition).or_else(resolution)
}
