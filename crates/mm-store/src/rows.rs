//! Slim rows for lists. Each list takes a fixed number of queries, however long it is.

mod files;
mod languages;
mod movies;
mod music;
mod tv;

use std::path::Path;

use mm_domain::rows::AttentionFlag;

/// Collects the flags whose condition holds, in the given order.
fn flags<const N: usize>(conditions: [(AttentionFlag, bool); N]) -> Vec<AttentionFlag> {
    conditions.into_iter().filter(|(_, holds)| *holds).map(|(flag, _)| flag).collect()
}

/// What the user hides needs no attention, and of a title that is gone only its video is missing.
fn calm(attention: &mut Vec<AttentionFlag>, hidden: bool, gone: bool) {
    attention.retain(|flag| !hidden && (!gone || *flag == AttentionFlag::MissingVideo));
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
