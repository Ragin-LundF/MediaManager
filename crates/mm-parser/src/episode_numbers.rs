//! Finds season and episode markers in one name.

use std::ops::Range;
use std::sync::LazyLock;

use regex::{Match, Regex};

use crate::text::{as_year, is_number, pattern};
use crate::tokens::Token;
use crate::vocabulary::{Marker, mark};

/// Longest range that is expanded: `E001-E201` names a whole pack, not one file.
const MAX_SPAN: u32 = 5;

/// `S01E02`, `S01E02-E03`, `S01E02E03`, `S01x02`, `S04 E12`
static SEASON_EPISODE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?i)(?:^|[^a-z0-9])s([0-9]{1,4})(?:[ .-]*ep?[ .]?|xe?)([0-9]{1,4})",
        r"((?:[ .-]*ep?[ .]?[0-9]{1,4}|x[0-9]{1,3}(?-u:\b)|-[0-9]{1,3}(?-u:\b))*)",
    ))
});
/// `1x02`, `1x02x03`, `1960x05`
static CROSSED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?i)(?:^|[^a-z0-9])([0-9]{1,2}|(?:19|20)[0-9]{2})x([0-9]{1,4})",
        r"((?:x[0-9]{1,3}(?-u:\b)|-[0-9]{1,3}(?-u:\b))*)",
    ))
});
/// `Episode 5`, `Folge 4`, `EP01`, `E05-E06`
static EPISODE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?i)(?:^|[^a-z0-9])(?:(?:episode|folge|ep)[ .-]*|e)([0-9]{1,4})",
        r"((?:[ .-]*ep?[ .]?[0-9]{1,4}|-[0-9]{1,3}(?-u:\b))*)",
    ))
});
/// `(1⁄8)` with the slashes that file names allow, `1 of 8`
static COUNTED: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)(?:^|[^0-9])([0-9]{1,2})(?:[⧸⁄]| ?of ?)([0-9]{1,2})(?:[^0-9]|$)"));
/// `Part 2`, `Part II`, `Teil 2`
static PART: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)(?:^|[^a-z])(?:part|pt|teil)[ .-]*([0-9]{1,2}|[ivx]+)(?-u:\b)"));
static CONTINUED: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)([ .-]*)(?:ep?|x)?[ .]?([0-9]{1,4})"));

static SEASON_WORD: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)(?:^|[^a-z])(?:season|staffel|saison|series|temporada)[ .-]?([0-9]{1,4})(?-u:\b)"));
static SEASON_LETTER: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)(?:^|[ .-])s[ .-]?([0-9]{1,2})(?:[ .-]|$)"));

/// Numbers found in a name.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub season: Option<u32>,
    pub episodes: Vec<u32>,
    /// The number counts through all seasons.
    pub is_absolute: bool,
    /// Where the marker ends; the title follows.
    pub end: usize,
}

impl Found {
    fn add(&mut self, episode: u32, is_range_end: bool) {
        match self.episodes.last() {
            Some(&last) if is_range_end => {
                if episode > last && episode - last <= MAX_SPAN {
                    self.episodes.extend(last + 1..=episode);
                }
            }
            _ if self.episodes.contains(&episode) => {}
            _ => self.episodes.push(episode),
        }
    }

    fn add_continued(&mut self, text: &str) {
        for captures in CONTINUED.captures_iter(text) {
            self.add(number(&captures[2]), captures[1].contains('-'));
        }
    }
}

/// At most four digits, so this cannot overflow.
fn number(digits: &str) -> u32 {
    digits.parse().unwrap_or(0)
}

/// Looks for a marker that clearly names an episode.
pub fn find_marked(name: &str) -> Option<Found> {
    find_with_season(&SEASON_EPISODE, name)
        .or_else(|| find_with_season(&CROSSED, name))
        .or_else(|| find_episode_word(name))
        .or_else(|| find_counted(name))
}

fn find_with_season(regex: &Regex, name: &str) -> Option<Found> {
    let mut found = Found::default();
    for captures in regex.captures_iter(name) {
        let (season, first) = (number(&captures[1]), number(&captures[2]));
        // "5.1x264" is sound and codec.
        let is_codec = matches!(first, 264 | 265);
        if is_codec || found.season.is_some_and(|known| known != season) {
            continue;
        }
        let whole = captures.get_match();
        // "01x02 - 01x05": the dash stands between two markers, or it is the first character of the second one.
        let between = name[found.end..captures.get(1).map_or(whole.start(), |season| season.start())].trim();
        let is_range_end =
            found.season.is_some() && matches!(between.to_ascii_lowercase().as_str(), "-" | "- s" | "-s");
        found.season = Some(season);
        found.add(first, is_range_end);
        found.add_continued(&captures[3]);
        found.end = whole.end();
    }
    found.season?;
    found.episodes.sort_unstable();
    Some(found)
}

fn find_episode_word(name: &str) -> Option<Found> {
    let captures = EPISODE.captures(name)?;
    let mut found = Found { end: captures.get_match().end(), ..Found::default() };
    found.add(number(&captures[1]), false);
    found.add_continued(&captures[2]);
    Some(found)
}

fn find_counted(name: &str) -> Option<Found> {
    let captures = COUNTED.captures(name)?;
    let (episode, count) = (number(&captures[1]), number(&captures[2]));
    let end = captures.get(2).map_or(name.len(), |count| count.end());
    (1..=count).contains(&episode).then(|| Found { episodes: vec![episode], end, ..Found::default() })
}

/// Season named in a file or folder name: `Staffel 2`, `Show.S02.German`.
pub fn find_season(name: &str) -> Option<u32> {
    if name.trim().eq_ignore_ascii_case("specials") {
        return Some(0);
    }
    season_digits(name).map(|digits| number(digits.as_str()))
}

fn season_digits(name: &str) -> Option<Match<'_>> {
    SEASON_WORD.captures(name).or_else(|| SEASON_LETTER.captures(name))?.get(1)
}

/// Blanks the number of the season, which is no episode: `Homeland - Staffel 8`.
pub fn without_season(name: &str) -> String {
    season_digits(name).map_or_else(|| name.to_owned(), |digits| blank(name, digits.range()))
}

/// Replaces a part of the name by spaces, so that all other positions stay.
pub fn blank(name: &str, span: Range<usize>) -> String {
    format!("{}{}{}", &name[..span.start], " ".repeat(span.len()), &name[span.end..])
}

/// The weakest hints, for names without a marker: `102 - Pilot`, `07`, `Mini Part II`, `[Group] Name - 12`.
///
/// `season` is what the name or its folders say. `show_words` is the number of tokens the show name takes.
pub fn find_unmarked(name: &str, tokens: &[Token], show_words: usize, season: Option<u32>) -> Option<Found> {
    let is_anime = tokens.first().is_some_and(|token| token.is_tag) || tokens.iter().any(is_checksum);
    let mut words: Vec<&Token> = tokens.iter().filter(|token| !token.is_tag).skip(show_words).collect();
    if !words.iter().any(|token| episode_digits(token).is_some()) {
        words = tokens.iter().filter(|token| token.is_tag && !is_checksum(token)).collect();
    }
    let digits_at = |position: usize| words.get(position).and_then(|token| episode_digits(token));

    // "05 - The Fall Part 2": a number at the start is the episode.
    let leading = (digits_at(0).is_some() && digits_at(1).is_none()).then_some(0);
    if leading.is_none()
        && !is_anime
        && let Some(found) = find_part(name)
    {
        return Some(found);
    }
    let position = leading.or_else(|| last_number(tokens, &words, is_anime))?;
    let digits = digits_at(position)?;
    let mut found = Found { end: words[position].end, ..Found::default() };
    if let Some(first) = range_start(name, &words, position) {
        found.add(first, false);
        found.add(number(digits), true);
        found.season = season;
        found.is_absolute = is_anime && season.is_none();
        return Some(found);
    }
    let is_special =
        position > 0 && matches!(words[position - 1].lower.as_str(), "special" | "specials" | "sp" | "ova" | "oav");
    if is_special {
        found.season = Some(0);
        found.add(number(digits), false);
        return Some(found);
    }
    read_digits(digits, season, is_anime, &mut found);
    Some(found)
}

fn read_digits(digits: &str, season: Option<u32>, is_anime: bool, found: &mut Found) {
    let value = number(digits);
    let (hundreds, rest) = (value / 100, value % 100);
    let is_absolute = is_anime || digits.len() == 4 || (digits.len() == 3 && hundreds == 0);
    let has_season_in_number = !is_anime && digits.len() >= 3 && hundreds > 0 && rest > 0;
    // Four digits hold a season only when it is confirmed, else "1015" would be season 10.
    let is_confirmed = season == Some(hundreds) || (season.is_none() && digits.len() == 3);
    if has_season_in_number && is_confirmed {
        found.season = Some(hundreds);
        found.add(rest, false);
    } else {
        found.season = season;
        found.is_absolute = is_absolute;
        found.add(value, false);
    }
}

fn find_part(name: &str) -> Option<Found> {
    let captures = PART.captures(name)?;
    let part: Match = captures.get(1)?;
    let episode = if is_number(part.as_str()) { number(part.as_str()) } else { roman(part.as_str()) };
    Some(Found { episodes: vec![episode], end: part.end(), ..Found::default() })
}

fn roman(text: &str) -> u32 {
    let value = |character: char| match character.to_ascii_lowercase() {
        'i' => 1,
        'v' => 5,
        _ => 10,
    };
    let mut total = 0;
    let mut following = 0;
    for current in text.chars().rev().map(value) {
        total = if current < following { total - current } else { total + current };
        following = current;
    }
    total
}

/// The last number of the title part, else of the whole name. Longer numbers win: they hold the season too.
fn last_number(tokens: &[Token], words: &[&Token], is_anime: bool) -> Option<usize> {
    let markers = mark(tokens);
    let tech_start = tokens
        .iter()
        .zip(&markers)
        .find(|(token, marker)| !token.is_tag && **marker == Some(Marker::Strong))
        .map_or(usize::MAX, |(token, _)| token.start);
    let is_marker =
        |word: &Token| tokens.iter().zip(&markers).any(|(token, marker)| token.start == word.start && marker.is_some());
    let numbers: Vec<(usize, usize)> = words
        .iter()
        .enumerate()
        .filter(|(_, word)| !is_marker(word))
        .filter_map(|(position, word)| Some((position, episode_digits(word)?.len())))
        .collect();
    let best = |candidates: &mut dyn Iterator<Item = &(usize, usize)>| {
        candidates
            .max_by_key(|(position, length)| if is_anime { (0, *position) } else { (*length, *position) })
            .copied()
    };
    best(&mut numbers.iter().filter(|(position, _)| words[*position].start < tech_start))
        // Behind the technical part single digits are sound channels.
        .or_else(|| best(&mut numbers.iter().filter(|(_, length)| *length > 1)))
        .map(|(position, _)| position)
}

/// First number of `01-02` when `position` is the second one.
fn range_start(name: &str, words: &[&Token], position: usize) -> Option<u32> {
    let previous = words[..position].last()?;
    let digits = episode_digits(previous)?;
    let is_joined = &name[previous.end..words[position].start] == "-";
    let (first, last) = (number(digits), number(episode_digits(words[position])?));
    (is_joined && first < last && last - first <= MAX_SPAN).then_some(first)
}

/// Digits of a token that can be an episode: up to four, not a year, with an optional version (`03v2`).
fn episode_digits<'a>(token: &Token<'a>) -> Option<&'a str> {
    let digits = match token.text.split_once(['v', 'V']) {
        Some((digits, version)) if is_number(version) => digits,
        _ => token.text,
    };
    (is_number(digits) && digits.len() <= 4 && as_year(digits).is_none()).then_some(digits)
}

/// The CRC32 at the end of anime names: `[A1B2C3D4]`.
fn is_checksum(token: &Token) -> bool {
    token.is_tag && token.text.len() == 8 && token.text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roman_numbers() {
        for (text, expected) in [("I", 1), ("iv", 4), ("IX", 9), ("XIV", 14), ("XX", 20)] {
            assert_eq!(roman(text), expected, "{text}");
        }
        // No number, but no panic either.
        roman("iiiiiiiiiiiivx");
    }
}
