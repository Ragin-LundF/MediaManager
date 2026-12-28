//! Preparation of names before they are split into tokens.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;
use time::OffsetDateTime;
use unicode_normalization::{UnicodeNormalization, is_nfc};

/// Stamp in the names of `OnlineTvRecorder` files: `Titel_12.11.10_22-00_arte_55_TVOON_DE`.
static RECORDING_STAMP: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"_[0-9]{2}\.[0-9]{2}\.[0-9]{2}[_ ]+[0-9]{2}-[0-9]{2}_"));

/// Compiles a pattern of this crate; every pattern is used by a test.
pub fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("the pattern is valid")
}

/// Composes accents (macOS stores them decomposed) and cuts the stamp of TV recordings.
pub fn normalize(name: &str) -> Cow<'_, str> {
    let name = match RECORDING_STAMP.find(name) {
        Some(stamp) if stamp.start() > 0 => &name[..stamp.start()],
        _ => name,
    };
    if is_nfc(name) { Cow::Borrowed(name) } else { Cow::Owned(name.nfc().collect()) }
}

/// Folders and file name of a path.
pub fn path_parts(path: &str) -> impl DoubleEndedIterator<Item = &str> {
    path.split(['/', '\\']).filter(|part| !part.is_empty())
}

/// The year, if the text is one a film or show can be from.
pub fn as_year(text: &str) -> Option<u16> {
    if text.len() != 4 || !is_number(text) {
        return None;
    }
    let next_year = OffsetDateTime::now_utc().year() + 1;
    text.parse().ok().filter(|year| (1900..=next_year).contains(&i32::from(*year)))
}

pub fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}
