//! Ids and the edition that media servers read from names: `{tmdb-603}`, `[imdbid-tt0133093]`, `{edition-Extended}`.

use std::borrow::Cow;
use std::sync::LazyLock;

use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::release::Edition;
use regex::{Captures, Regex};

use crate::text::pattern;

static MARKER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?i)\{edition-(?<edition>[^{}]+)\}",
        r"|[\[{(]?(?-u:\b)(?:imdb(?:id)?[ ._=-]?)?(?<imdb>tt[0-9]{7,})(?-u:\b)[\]})]?",
        r"|[\[{(]?(?-u:\b)(?<provider>tmdb|tvdb|tvmaze)(?:id)?[ ._=-]?(?<id>[0-9]+)(?-u:\b)[\]})]?",
    ))
});

#[derive(Default)]
pub struct Marked {
    pub ids: Vec<ExternalId>,
    pub edition: Option<Edition>,
}

/// Takes the markers out of the name.
pub fn extract(name: &str) -> (Cow<'_, str>, Marked) {
    let mut marked = Marked::default();
    let rest = MARKER.replace_all(name, |captures: &Captures| {
        if let Some(edition) = captures.name("edition") {
            marked.edition = Some(edition_of(edition.as_str()));
        } else if let Some(imdb) = captures.name("imdb") {
            marked.ids.push(ExternalId { provider: Provider::Imdb, value: imdb.as_str().to_ascii_lowercase() });
        } else {
            marked
                .ids
                .push(ExternalId { provider: Provider::from(&captures["provider"]), value: captures["id"].into() });
        }
        " "
    });
    (rest, marked)
}

/// Known editions in any spelling, everything else as free text.
fn edition_of(text: &str) -> Edition {
    let tokens = crate::tokens::tokenize(text);
    match crate::vocabulary::edition_at(&tokens, 0) {
        Some((edition, length)) if length == tokens.len() => edition,
        _ => Edition::from(text),
    }
}
