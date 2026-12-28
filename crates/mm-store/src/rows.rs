//! Slim rows for lists. Each list takes a fixed number of queries, however long it is.

mod files;
mod movies;
mod tv;

use std::path::Path;

use mm_domain::rows::AttentionFlag;

/// Collects the flags whose condition holds, in the given order.
fn flags<const N: usize>(conditions: [(AttentionFlag, bool); N]) -> Vec<AttentionFlag> {
    conditions.into_iter().filter(|(_, holds)| *holds).map(|(flag, _)| flag).collect()
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
