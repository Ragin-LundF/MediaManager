//! Names of episodes.

use std::ops::Range;
use std::sync::LazyLock;

use mm_domain::parsed::ParsedName;
use regex::{Captures, Regex};
use time::{Date, Month};

use crate::episode_numbers::{Found, blank, find_marked, find_season, find_unmarked, without_season};
use crate::movies::parse_name;
use crate::stacks::disc_marker;
use crate::text::{normalize, path_parts, pattern};
use crate::title::Words;
use crate::tokens::{Token, remove_bad_words, tokenize};
use crate::vocabulary::mark;
use crate::{extensions, facts, name_ids};

static DATE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?:^|[^0-9])(?:([0-9]{4})[.-]([0-9]{2})[.-]([0-9]{2})",
        r"|([0-9]{2})[.-]([0-9]{2})[.-]([0-9]{4}))(?:[^0-9]|$)",
    ))
});
/// Would read as season and episode: `1920x800`.
static DIMENSIONS: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)(?-u:\b)[0-9]{3,4}x[0-9]{3,4}(?-u:\b)"));
static SEASON_FOLDER: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)^(?:(?:season|staffel|saison|series|temporada)[ ._-]*([0-9]{1,4})|s([0-9]{1,2}))$"));

/// Season of a folder that holds nothing but one season (`Season 1`, `Staffel 02`, `S03`); 0 for `Specials`.
#[must_use]
pub fn season_folder(name: &str) -> Option<u32> {
    let name = name.trim();
    if name.eq_ignore_ascii_case("specials") {
        return Some(0);
    }
    let captures = SEASON_FOLDER.captures(name)?;
    captures.get(1).or(captures.get(2))?.as_str().parse().ok()
}

/// Films, not episodes: `4x4 (2019)`, `10x10 (2018)`.
static CROSSED_FILM: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)^([0-9]{1,2})x([0-9]{1,2})(?-u:\b)[ ._]*([(\[]?(?:19|20)[0-9]{2}(?-u:\b))?"));

/// Whether a file or folder name says both season and episode, like `S01E02` or `1x02`. A bare number, a part or a year
/// says neither.
#[must_use]
pub fn names_an_episode(name: &str) -> bool {
    let is_film = |film: Captures| film[2].len() == 1 || film[1] == film[2] && film.get(3).is_some();
    if CROSSED_FILM.captures(name).is_some_and(is_film) {
        return false;
    }
    names_of(name)
        .last()
        .is_some_and(|name| find_marked(name).is_some_and(|found| found.season.or_else(|| find_season(name)).is_some()))
}

/// Reads an episode from its path below the show folder, e.g. `Season 1/Dark.S01E01.Geheimnisse.mkv`.
///
/// `title` is the title of the show. An absolute number is in `episodes` too, as an episode of season 1 (or of the
/// season its folder names). `episodes` stays empty when the name holds no number.
#[must_use]
pub fn parse_episode(show_folder: &str, path: &str, bad_words: &[String]) -> ParsedName {
    let show = parse_name(show_folder, bad_words);
    let mut parsed = ParsedName { title: show.title, year: show.year, ..ParsedName::default() };
    let names = names_of(path);
    let Some(file) = names.last() else {
        return parsed;
    };
    let file = if let Some((base, part)) = disc_marker(file) {
        parsed.part = Some(part);
        base
    } else {
        file.clone()
    };
    let folders = &names[..names.len() - 1];
    let folder_season =
        || folders.iter().rev().find_map(|folder| find_season(folder).or_else(|| find_marked(folder)?.season));

    let (name, found) = if let Some(hit) = find_in_name(&file, &mut parsed) {
        (file.as_str(), Some(hit))
    } else if let Some((folder, hit)) =
        folders.iter().rev().find_map(|folder| Some((folder, find_in_name(folder, &mut parsed)?)))
    {
        (folder.as_str(), Some(hit))
    } else {
        let without_season = without_season(&file);
        let tokens = tokenize(&without_season);
        let season = find_season(&file).or_else(folder_season);
        let show_words = show_words(&tokens, &parsed.title);
        (file.as_str(), find_unmarked(&without_season, &tokens, show_words, season))
    };

    let end = found.as_ref().map(|found| found.end);
    if let Some(found) = found {
        apply(found, find_season(name).or_else(folder_season), &mut parsed);
    } else {
        parsed.season = find_season(name).or_else(folder_season);
    }
    read_title(name, end, bad_words, &mut parsed);
    parsed
}

/// Folders and file name without extension, ready for the patterns. The insides of a disc are left out.
fn names_of(path: &str) -> Vec<String> {
    let is_disc = |part: &str| ["video_ts", "bdmv", "hvdvd_ts"].iter().any(|disc| part.eq_ignore_ascii_case(disc));
    let parts: Vec<&str> = path_parts(path).collect();
    let parts = &parts[..parts.iter().position(|part| is_disc(part)).unwrap_or(parts.len())];
    parts
        .iter()
        .map(|part| {
            let name = normalize(extensions::split(part).0).replace('_', " ");
            let (name, _) = name_ids::extract(&name);
            DIMENSIONS.replace_all(&name, " ").into_owned()
        })
        .collect()
}

/// A date or a clear marker.
fn find_in_name(name: &str, parsed: &mut ParsedName) -> Option<Found> {
    let Some((date, span)) = find_date(name) else {
        return find_marked(name);
    };
    // The digits of the date must not be read as numbers, so they are blanked.
    let mut found = find_marked(&blank(name, span.clone()));
    if let Some(date) = date {
        parsed.air_date = Some(date);
        let found = found.get_or_insert_with(|| Found { end: span.end, ..Found::default() });
        found.season = found.season.or(u32::try_from(date.year()).ok());
    }
    // Digits that are no date say nothing about the episode either.
    found.or(Some(Found { end: span.end, ..Found::default() }))
}

/// The date in a name with its position; no date when the digits cannot be one.
fn find_date(name: &str) -> Option<(Option<Date>, Range<usize>)> {
    let captures = DATE.captures(name)?;
    let (year, month, day) = match (captures.get(1), captures.get(2), captures.get(3)) {
        (Some(year), Some(month), Some(day)) => (year, month, day),
        _ => (captures.get(6)?, captures.get(5)?, captures.get(4)?),
    };
    let span = year.start().min(day.start())..year.end().max(day.end());
    Some((date_of(year.as_str(), month.as_str(), day.as_str()), span))
}

fn date_of(year: &str, month: &str, day: &str) -> Option<Date> {
    let year = year.parse().ok().filter(|year| *year > 0)?;
    let month = Month::try_from(month.parse::<u8>().ok()?).ok()?;
    let day = day.parse().ok().filter(|day| (1..=31).contains(day))?;
    Date::from_calendar_date(year, month, month.length(year).min(day)).ok()
}

/// Number of tokens at the start of a name that repeat the show title.
fn show_words(tokens: &[Token], show_title: &str) -> usize {
    let show = tokenize(show_title);
    let words: Vec<_> = tokens.iter().filter(|token| !token.is_tag).collect();
    let repeats_show =
        words.len() > show.len() && show.iter().zip(&words).all(|(show, token)| show.lower == token.lower);
    if repeats_show { show.len() } else { 0 }
}

fn apply(found: Found, named_season: Option<u32>, parsed: &mut ParsedName) {
    let default_season = (!found.episodes.is_empty()).then_some(1);
    parsed.season = found.season.or(named_season).or(default_season);
    if found.is_absolute {
        parsed.absolute_episodes.clone_from(&found.episodes);
    }
    parsed.episodes = found.episodes;
}

/// Title and release facts from the text behind the episode marker.
fn read_title(name: &str, marker_end: Option<usize>, bad_words: &[String], parsed: &mut ParsedName) {
    let rest = &name[marker_end.unwrap_or(0)..];
    let tokens = remove_bad_words(tokenize(rest), bad_words);
    let markers = mark(&tokens);
    let start = if marker_end.is_none() { show_words(&tokens, &parsed.title) } else { 0 };
    let words = Words { name: rest, tokens, markers };
    let end = words.title_end(start, None).max(start);
    parsed.episode_title = words.title(start, end);
    facts::read(&words, end..words.tokens.len(), parsed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_season_with_an_episode_names_an_episode() {
        for name in
            ["Dark.S01E02.mkv", "Dark 1x02 - Lies.mkv", "Staffel 1 Folge 2.mkv", "Show.S02E10.1080p.WEB-GRP", "1x01"]
        {
            assert!(names_an_episode(name), "{name}");
        }
        let films = [
            "Apollo 13.mkv",
            "Ocean's 11.mkv",
            "1917.mkv",
            "Fargo (1996).mkv",
            "Dune Part 1.mkv",
            "102.mkv",
            "4x4 (2019).mkv",
            "10x10.2018.mkv",
        ];
        for name in films.into_iter().chain(["Star Wars Episode 4.mkv", "Heat 5.1x264.mkv", "Up 1920x800.mkv", "a CD1"])
        {
            assert!(!names_an_episode(name), "{name}");
        }
    }
}
