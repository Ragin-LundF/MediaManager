//! Rates search results against what was searched.

pub mod albums;
mod titles;

use mm_domain::scraped::{MatchReason, SearchResult};

use crate::provider::SearchQuery;
pub use titles::{SAME, similarity};

/// Below the same title in the search language, so that one wins.
const ALTERNATIVE_TITLE_PENALTY: f32 = 0.02;
pub const SIMILAR_TITLE: f32 = 0.7;
const YEAR_CLOSE_PENALTY: f32 = 0.05;
const YEAR_UNKNOWN_PENALTY: f32 = 0.1;
const YEAR_DIFFERS_PENALTY: f32 = 0.3;
const RUNTIME_DIFFERS_PENALTY: f32 = 0.1;
/// Other cuts and PAL speed-up change the runtime a little.
const RUNTIME_TOLERANCE_MINUTES: u32 = 10;
const RUNTIME_TOLERANCE_PERCENT: u32 = 15;

/// How many results are looked at in detail when the search alone gives no clear match.
pub const MAX_DETAILED: usize = 3;

/// A search result with the facts that are only used to rate it.
pub struct Candidate {
    pub result: SearchResult,
    pub alternative_titles: Vec<String>,
    pub runtime_minutes: Option<u32>,
}

impl Candidate {
    pub fn rate(&mut self, query: &SearchQuery) {
        let (title_score, title_reason) = self.rate_title(&query.title);
        let (year_penalty, year_reason) = rate_year(query.year, self.result.year);
        let (runtime_penalty, runtime_reason) = rate_runtime(query.runtime_minutes, self.runtime_minutes);
        self.result.score = (title_score - year_penalty - runtime_penalty).clamp(0.0, 1.0);
        self.result.reasons = [Some(title_reason), year_reason, runtime_reason].into_iter().flatten().collect();
    }

    fn rate_title(&self, wanted: &str) -> (f32, MatchReason) {
        let best = |titles: &mut dyn Iterator<Item = &String>| {
            titles.map(|title| titles::similarity(wanted, title)).fold(0.0, f32::max)
        };
        let main = best(&mut std::iter::once(&self.result.title).chain(&self.result.original_title));
        if main >= titles::SAME {
            return (main, MatchReason::SameTitle);
        }
        let alternative = best(&mut self.alternative_titles.iter());
        if alternative >= titles::SAME {
            return (alternative - ALTERNATIVE_TITLE_PENALTY, MatchReason::SameAlternativeTitle);
        }
        let score = main.max(alternative - ALTERNATIVE_TITLE_PENALTY);
        (score, if score >= SIMILAR_TITLE { MatchReason::SimilarTitle } else { MatchReason::TitleDiffers })
    }
}

fn rate_year(wanted: Option<u16>, found: Option<u16>) -> (f32, Option<MatchReason>) {
    match (wanted, found) {
        (None, _) => (0.0, None),
        (Some(_), None) => (YEAR_UNKNOWN_PENALTY, None),
        (Some(wanted), Some(found)) => match wanted.abs_diff(found) {
            0 => (0.0, Some(MatchReason::YearFits)),
            1 => (YEAR_CLOSE_PENALTY, Some(MatchReason::YearClose)),
            _ => (YEAR_DIFFERS_PENALTY, Some(MatchReason::YearDiffers)),
        },
    }
}

fn rate_runtime(wanted: Option<u32>, found: Option<u32>) -> (f32, Option<MatchReason>) {
    let (Some(wanted), Some(found)) = (wanted, found) else {
        return (0.0, None);
    };
    let tolerance = RUNTIME_TOLERANCE_MINUTES.max(wanted.saturating_mul(RUNTIME_TOLERANCE_PERCENT) / 100);
    if wanted.abs_diff(found) <= tolerance {
        (0.0, Some(MatchReason::RuntimeFits))
    } else {
        (RUNTIME_DIFFERS_PENALTY, Some(MatchReason::RuntimeDiffers))
    }
}

/// Best first; equal ones stay in the order of the provider.
pub fn sort(candidates: &mut [Candidate]) {
    candidates.sort_by(|left, right| right.result.score.total_cmp(&left.result.score));
}

/// The result that can be taken without asking the user: the only one with the same title and a year that is at
/// most one off. `None` when there is no or more than one such result, or when no year was searched.
#[must_use]
pub fn clear_match(results: &[SearchResult]) -> Option<&SearchResult> {
    let mut fitting = results.iter().filter(|result| fits(result));
    let only = fitting.next()?;
    fitting.next().is_none().then_some(only)
}

/// Whether looking at more details can change the outcome of `clear_match`.
pub fn needs_details(candidates: &[Candidate]) -> bool {
    candidates.iter().filter(|candidate| fits(&candidate.result)).count() != 1
}

fn fits(result: &SearchResult) -> bool {
    let has = |reasons: [MatchReason; 2]| reasons.iter().any(|reason| result.reasons.contains(reason));
    has([MatchReason::SameTitle, MatchReason::SameAlternativeTitle])
        && has([MatchReason::YearFits, MatchReason::YearClose])
}

#[cfg(test)]
mod tests;
