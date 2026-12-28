//! Slim rows for lists. Each list takes a fixed number of queries, however long it is.

mod files;
mod movies;
mod tv;

use mm_domain::rows::AttentionFlag;

/// Collects the flags whose condition holds, in the given order.
fn flags<const N: usize>(conditions: [(AttentionFlag, bool); N]) -> Vec<AttentionFlag> {
    conditions.into_iter().filter(|(_, holds)| *holds).map(|(flag, _)| flag).collect()
}
