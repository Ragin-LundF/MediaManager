//! Names of movies.

use mm_domain::parsed::ParsedName;
use mm_domain::release::MediaSource;

use crate::stacks::disc_marker;
use crate::text::{as_year, normalize};
use crate::title::Words;
use crate::tokens::{Token, remove_bad_words, tokenize};
use crate::vocabulary::{Marker, edition_at, mark};
use crate::{extensions, facts, name_ids};

/// Reads a movie from its file name and, when the folder holds only this movie, from the folder name.
///
/// The folder gives the title, unless only the file has a year. The other name adds what is missing.
/// For a disc folder (`Heat (1995)/VIDEO_TS`) pass the disc folder as `file`.
#[must_use]
pub fn parse_movie(folder: Option<&str>, file: &str, bad_words: &[String]) -> ParsedName {
    let stem = extensions::split(file).0;
    let mut from_file = parse_name(stem, bad_words);
    // `TS` is not the one of a telesync here.
    from_file.source = disc_source(stem).or(from_file.source);
    let Some(folder) = folder else {
        return from_file;
    };
    let from_folder = parse_name(folder, bad_words);
    // Only the file knows for sure which part and version it is.
    let part = from_file.part.or(from_folder.part);
    let version = from_file.version.clone().or_else(|| from_folder.version.clone());
    let (mut parsed, other) = if from_folder.year.is_none() && from_file.year.is_some() {
        (from_file, from_folder)
    } else {
        (from_folder, from_file)
    };
    parsed.part = part;
    parsed.version = version;
    parsed.edition = parsed.edition.or(other.edition);
    parsed.source = parsed.source.or(other.source);
    parsed.resolution = parsed.resolution.or(other.resolution);
    if parsed.languages.is_empty() {
        parsed.languages = other.languages;
        parsed.dual_language |= other.dual_language;
    }
    for id in other.ids {
        if parsed.ids.iter().all(|known| known.provider != id.provider) {
            parsed.ids.push(id);
        }
    }
    parsed
}

fn disc_source(name: &str) -> Option<MediaSource> {
    match name.to_ascii_uppercase().as_str() {
        "VIDEO_TS" => Some(MediaSource::Dvd),
        "BDMV" => Some(MediaSource::Bluray),
        "HVDVD_TS" => Some(MediaSource::HdDvd),
        _ => None,
    }
}

/// Reads one name without extension.
pub fn parse_name(raw_name: &str, bad_words: &[String]) -> ParsedName {
    let name = normalize(raw_name);
    let (name, marked) = name_ids::extract(&name);
    let (name, part) = match disc_marker(&name) {
        Some((base, part)) => (base.into(), Some(part)),
        None => (name, None),
    };
    let tokens = remove_bad_words(tokenize(&name), bad_words);
    let markers = mark(&tokens);
    let words = Words { name: &name, tokens, markers };

    let year = find_year(&words.tokens);
    let year_position = year.map(|(position, _)| position);
    let first_word = first_title_word(&words);
    let title_start = first_word.map_or(usize::MAX, |position| {
        // "The Final Cut" as a whole is the title.
        position + edition_at(&words.tokens, position).map_or(1, |(_, length)| length)
    });
    let end = words.title_end(title_start, year_position);
    let end = other_title_start(&words.tokens[..end]).unwrap_or(end);
    let title = words
        .title(0, end)
        .or_else(|| year_position.map(|position| join(&words.tokens[..position])))
        .unwrap_or_else(|| raw_name.trim().to_owned());

    let mut parsed = ParsedName {
        title,
        year: year.map(|(_, year)| year),
        edition: marked.edition,
        ids: marked.ids,
        part,
        version: year_position.and_then(|position| version_label(&name[words.tokens[position].end..])),
        ..ParsedName::default()
    };
    // Markers in front of the title ("UNRATED movie"), then everything behind it.
    facts::read(&words, 0..first_word.unwrap_or(0).min(end), &mut parsed);
    facts::read(&words, end..words.tokens.len(), &mut parsed);
    parsed
}

fn join(tokens: &[Token]) -> String {
    tokens.iter().map(|token| token.text).collect::<Vec<_>>().join(" ")
}

/// The last year that is not the first word: `2012 (2009)` is the film "2012" from 2009.
fn find_year(tokens: &[Token]) -> Option<(usize, u16)> {
    let mut candidates = tokens.iter().enumerate().skip(1).rev();
    candidates.find_map(|(position, token)| as_year(token.text).map(|year| (position, year)))
}

/// The first word that can carry a title. Articles cannot: "The Final Cut" is not a cut of "The".
fn first_title_word(words: &Words) -> Option<usize> {
    let is_article = |word: &str| matches!(word, "a" | "an" | "the" | "der" | "die" | "das" | "ein" | "eine");
    words
        .tokens
        .iter()
        .zip(&words.markers)
        .position(|(token, marker)| !token.is_tag && *marker != Some(Marker::Strong) && !is_article(&token.lower))
}

/// Position of an `AKA` between two titles.
fn other_title_start(title: &[Token]) -> Option<usize> {
    let position = title.iter().position(|token| token.lower == "aka")?;
    (position > 0 && position + 1 < title.len()).then_some(position)
}

/// The label behind a year in brackets: `(1995) - 1080p` or `(1995) [1080p]`.
fn version_label(after_year: &str) -> Option<String> {
    let rest = after_year.strip_prefix([')', ']'])?.trim_start();
    let label = match rest.strip_prefix("- ") {
        Some(label) => label,
        None => rest.strip_prefix('[')?.split(']').next()?,
    };
    let label = label.trim();
    (!label.is_empty()).then(|| label.to_owned())
}
