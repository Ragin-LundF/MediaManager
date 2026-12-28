//! Facts about the release from the words around the title.

use std::ops::Range;

use mm_domain::parsed::ParsedName;
use mm_domain::release::MediaSource;

use crate::languages;
use crate::title::Words;
use crate::vocabulary::{edition_at, resolution_of, source_at};

/// Fills the facts that are still missing from the given tokens.
pub fn read(words: &Words, range: Range<usize>, parsed: &mut ParsedName) {
    let tokens = &words.tokens[range];
    let mut is_uhd = false;
    for (position, token) in tokens.iter().enumerate() {
        let word = token.lower.as_str();
        let next = tokens.get(position + 1).map_or("", |token| token.lower.as_str());
        let previous = if position > 0 { tokens[position - 1].lower.as_str() } else { "" };
        parsed.source = parsed.source.or_else(|| source_at(tokens, position));
        parsed.resolution = parsed.resolution.or_else(|| resolution_of(word));
        if parsed.edition.is_none() {
            parsed.edition = edition_at(tokens, position).map(|(edition, _)| edition);
        }
        is_uhd |= word == "uhd";
        parsed.dual_language |= (word == "dl" && previous != "web") || (word == "dual" && next != "layer");
        // "ENG.SUBS" speaks of the subtitles.
        if let Some(code) = languages::code_in_release(word)
            && !matches!(next, "sub" | "subs" | "subbed")
            && !parsed.languages.iter().any(|language| language == code)
        {
            parsed.languages.push(code.to_owned());
        }
    }
    if is_uhd && parsed.source == Some(MediaSource::Bluray) {
        parsed.source = Some(MediaSource::UhdBluray);
    }
}
