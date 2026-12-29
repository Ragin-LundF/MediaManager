use mm_domain::metadata::{ExternalId, Provider};

use super::*;

fn candidate(title: &str, year: Option<u16>) -> Candidate {
    Candidate {
        result: SearchResult {
            id: ExternalId { provider: Provider::Tmdb, value: title.to_owned() },
            title: title.to_owned(),
            original_title: None,
            year,
            overview: None,
            poster_url: None,
            score: 0.0,
            reasons: Vec::new(),
            music: None,
        },
        alternative_titles: Vec::new(),
        runtime_minutes: None,
    }
}

fn query(title: &str, year: Option<u16>) -> SearchQuery {
    SearchQuery { title: title.to_owned(), year, runtime_minutes: None, ..SearchQuery::default() }
}

fn rated(mut candidates: Vec<Candidate>, query: &SearchQuery) -> Vec<SearchResult> {
    for candidate in &mut candidates {
        candidate.rate(query);
    }
    sort(&mut candidates);
    candidates.into_iter().map(|candidate| candidate.result).collect()
}

#[test]
fn the_year_decides_between_remakes() {
    let found =
        vec![candidate("Dune", Some(1984)), candidate("Dune", Some(2021)), candidate("Dune Drifter", Some(2021))];
    let results = rated(found, &query("Dune", Some(2021)));
    assert_eq!(results[0].reasons, [MatchReason::SameTitle, MatchReason::YearFits]);
    assert_eq!(clear_match(&results).and_then(|result| result.year), Some(2021));
    let remake = results.iter().find(|result| result.year == Some(1984)).unwrap();
    assert_eq!(remake.reasons, [MatchReason::SameTitle, MatchReason::YearDiffers]);
    assert!(remake.score > 0.0 && remake.score < results[0].score);
}

#[test]
fn unsure_results_are_no_clear_match() {
    let two_fitting = vec![candidate("Alone", Some(2020)), candidate("Alone", Some(2021))];
    assert_eq!(clear_match(&rated(two_fitting, &query("Alone", Some(2020)))), None);
    assert_eq!(clear_match(&rated(vec![candidate("Alone", Some(2020))], &query("Alone", None))), None);
    assert_eq!(clear_match(&rated(vec![candidate("Alone", None)], &query("Alone", Some(2020)))), None);
    assert_eq!(clear_match(&rated(vec![candidate("Alone Now", Some(2020))], &query("Alone", Some(2020)))), None);
}

#[test]
fn other_titles_count_a_little_less_than_the_main_one() {
    let mut original = candidate("Money Heist", Some(2017));
    original.result.original_title = Some("La casa de papel".to_owned());
    let mut alternative = candidate("Money Heist", Some(2017));
    alternative.alternative_titles = vec!["Haus des Geldes".to_owned(), "La casa de papel".to_owned()];

    let results = rated(vec![alternative, original], &query("La Casa de Papel", Some(2017)));
    assert_eq!(results[0].reasons[0], MatchReason::SameTitle);
    assert_eq!(results[1].reasons[0], MatchReason::SameAlternativeTitle);
    assert!(results[0].score > results[1].score);
}

#[test]
fn the_runtime_breaks_a_tie() {
    let mut short = candidate("Heat", Some(1995));
    short.runtime_minutes = Some(12);
    let mut long = candidate("Heat", Some(1995));
    long.runtime_minutes = Some(170);
    let query = SearchQuery { runtime_minutes: Some(163), ..query("Heat", Some(1995)) };
    let results = rated(vec![short, long], &query);
    assert!(results[0].reasons.contains(&MatchReason::RuntimeFits));
    assert!(results[1].reasons.contains(&MatchReason::RuntimeDiffers));
}
