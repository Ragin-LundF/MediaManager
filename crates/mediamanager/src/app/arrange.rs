//! Which titles of a library a list shows, and in which order.

use std::cmp::Reverse;

use super::title::{Gap, Title};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Added,
    Title,
    Year,
    Rating,
    Runtime,
}

impl Sort {
    pub const ALL: [Self; 5] = [Self::Added, Self::Title, Self::Year, Self::Rating, Self::Runtime];
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Filter {
    pub gap: Option<Gap>,
    pub text: String,
    pub sort: Sort,
}

/// Indices into `titles`, which are sorted by [`Sort::Added`] already. Takes a few milliseconds for 5,000 titles, so
/// run it on a worker.
pub fn arrange(titles: &[Title], filter: &Filter) -> Vec<usize> {
    let text = filter.text.to_lowercase();
    let mut shown: Vec<usize> = titles
        .iter()
        .enumerate()
        .filter(|(_, title)| filter.gap.is_none_or(|gap| title.has(gap)) && title.search_text.contains(&text))
        .map(|(index, _)| index)
        .collect();
    match filter.sort {
        Sort::Added => {}
        Sort::Title => shown.sort_by(|a, b| titles[*a].sort_text.cmp(&titles[*b].sort_text)),
        Sort::Year => shown.sort_by_key(|index| Reverse(titles[*index].year())),
        Sort::Rating => shown.sort_by(|a, b| {
            let rating = |index: &usize| titles[*index].rating().unwrap_or(-1.);
            rating(b).total_cmp(&rating(a))
        }),
        Sort::Runtime => shown.sort_by_key(|index| Reverse(titles[*index].runtime_minutes())),
    }
    shown
}

/// Up to `limit` titles whose name contains `text`, and how many there are in all.
pub fn search<'a>(titles: impl Iterator<Item = &'a Title>, text: &str, limit: usize) -> (Vec<&'a Title>, usize) {
    let text = text.to_lowercase();
    let mut found = Vec::new();
    let mut count = 0;
    for title in titles.filter(|title| title.search_text.contains(&text)) {
        count += 1;
        if found.len() < limit {
            found.push(title);
        }
    }
    (found, count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::demo;

    fn names(titles: &[Title], filter: &Filter) -> Vec<String> {
        arrange(titles, filter).into_iter().map(|index| titles[index].name().to_owned()).collect()
    }

    #[test]
    fn titles_sort_without_their_article() {
        let titles = demo::movies();
        let filter = Filter { text: "kestrel".into(), sort: Sort::Title, ..Default::default() };
        assert_eq!(names(&titles, &filter), ["Kestrel Down", "Kestrel Rising"]);
        let sorted = names(&titles, &Filter { sort: Sort::Title, ..Default::default() });
        let position = |name: &str| sorted.iter().position(|title| title == name).unwrap();
        assert!(position("The Salt Cartographer") > position("Paper Lighthouse"));
        assert!(position("Das Haus am Siel") < position("Kestrel Down"));
    }

    #[test]
    fn a_gap_keeps_only_titles_with_that_gap() {
        let titles = demo::movies();
        let shown = arrange(&titles, &Filter { gap: Some(Gap::Poster), ..Default::default() });
        assert!(!shown.is_empty() && shown.len() < titles.len() / 10);
        assert!(shown.iter().all(|index| titles[*index].has(Gap::Poster)));
    }

    #[test]
    fn five_thousand_titles_are_arranged_fast() {
        let titles = demo::movies();
        let start = std::time::Instant::now();
        for sort in Sort::ALL {
            assert_eq!(arrange(&titles, &Filter { sort, ..Default::default() }).len(), titles.len());
        }
        // N: 50 ms for one run in a release build; this is a debug build of five.
        assert!(start.elapsed().as_millis() < 250, "{:?}", start.elapsed());
    }
}
