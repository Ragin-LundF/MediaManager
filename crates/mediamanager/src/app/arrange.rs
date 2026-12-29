//! Which titles of a library a list shows, and in which order.

use mm_domain::library::LibraryRoot;
use serde::{Deserialize, Serialize};

use super::criteria::{Criterion, fits};
use super::field::Field;
use super::folders::{self, Level, Place};
use super::library_look::Order;
use super::title::{Gap, Title, fold};

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub gap: Option<Gap>,
    pub text: String,
    pub criteria: Vec<Criterion>,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Shows the same titles: the order of the criteria does not matter.
    pub fn is_same(&self, other: &Self) -> bool {
        let has_all = |a: &Self, b: &Self| a.criteria.iter().all(|criterion| b.criteria.contains(criterion));
        self.gap == other.gap && self.text == other.text && has_all(self, other) && has_all(other, self)
    }

    pub fn toggle(&mut self, criterion: &Criterion) {
        let before = self.criteria.len();
        self.criteria.retain(|chosen| chosen != criterion);
        if self.criteria.len() == before {
            self.criteria.push(criterion.clone());
        }
    }
}

/// What a list shows.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Arranged {
    /// Indices into the titles that are listed one by one.
    pub shown: Vec<usize>,
    /// The first position in `shown` of every letter, when sorted by title or artist.
    pub letters: Vec<(char, usize)>,
    /// The open folder, when the titles are shown by folder.
    pub level: Option<Level>,
}

impl Arranged {
    /// All titles that fit the filter, also those in the folders on the page.
    pub fn fitting(&self) -> &[usize] {
        self.level.as_ref().map_or(&self.shown, |level| &level.below)
    }

    /// Of these only what is in the folder at `place`, sorted into its folders.
    pub fn in_folder(self, titles: &[Title], filter: &Filter, by: Field, roots: &[LibraryRoot], place: &Place) -> Self {
        let mut level = folders::level(titles, &self.shown, roots, place, filter);
        let shown = std::mem::take(&mut level.listed);
        let letters = if self.letters.is_empty() { Vec::new() } else { letters(titles, &shown, by) };
        Self { shown, letters, level: Some(level) }
    }
}

/// `titles` are newest first. Hidden ones and those that are gone show only when the filter asks for them, then alone. Takes a few milliseconds for 5,000 titles, so run it on a worker.
pub fn arrange(titles: &[Title], filter: &Filter, order: Order) -> Arranged {
    let text = fold(&filter.text);
    let asks_for = |criterion| filter.criteria.contains(&criterion);
    let (of_hidden, of_gone) = (asks_for(Criterion::Hidden), asks_for(Criterion::VideoGone));
    let mut shown: Vec<usize> = titles
        .iter()
        .enumerate()
        .filter(|(_, title)| {
            let is_asked_for = match (title.is_gone(), title.is_hidden()) {
                (true, _) => of_gone,
                (false, true) => of_hidden,
                (false, false) => !of_gone && !of_hidden,
            };
            is_asked_for
                && filter.gap.is_none_or(|gap| title.has(gap))
                && title.search_text.contains(&text)
                && (filter.criteria.is_empty() || fits(title, &filter.criteria))
        })
        .map(|(index, _)| index)
        .collect();
    let high_first = order.by.starts_high() != order.reversed;
    shown.sort_by(|a, b| order.by.compare(&titles[*a], &titles[*b], high_first));
    let has_letters = matches!(order.by, Field::Title | Field::Artist);
    let letters = if has_letters { letters(titles, &shown, order.by) } else { Vec::new() };
    Arranged { shown, letters, level: None }
}

fn letters(titles: &[Title], shown: &[usize], by: Field) -> Vec<(char, usize)> {
    let mut letters: Vec<(char, usize)> = Vec::new();
    for (position, index) in shown.iter().enumerate() {
        let letter = titles[*index].letter(by);
        if letters.iter().all(|(known, _)| *known != letter) {
            letters.push((letter, position));
        }
    }
    letters
}

/// Up to `limit` listed titles whose name contains `text`, and how many there are in all.
pub fn search<'a>(titles: impl Iterator<Item = &'a Title>, text: &str, limit: usize) -> (Vec<&'a Title>, usize) {
    let text = fold(text);
    let mut found = Vec::new();
    let mut count = 0;
    for title in titles.filter(|title| title.is_listed() && title.search_text.contains(&text)) {
        count += 1;
        if found.len() < limit {
            found.push(title);
        }
    }
    (found, count)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use mm_domain::release::Resolution;

    use super::*;
    use crate::app::criteria::Facet;
    use crate::app::demo;
    use crate::app::title::TitleRow;

    const BY_TITLE: Order = Order { by: Field::Title, reversed: false };

    fn names(titles: &[Title], filter: &Filter, order: Order) -> Vec<String> {
        arrange(titles, filter, order).shown.into_iter().map(|index| titles[index].name().to_owned()).collect()
    }

    #[test]
    fn a_title_that_is_gone_shows_only_when_asked_for() {
        let mut titles = demo::movies();
        titles.truncate(3);
        for (index, (gone, hidden)) in [(true, false), (true, true), (false, true)].into_iter().enumerate() {
            let TitleRow::Movie(row) = &mut titles[index].row else { panic!("a movie") };
            (row.gone, row.hidden) = (gone, hidden);
        }
        titles.push(demo::show());
        let shown = |criteria: &[Criterion]| {
            let filter = Filter { criteria: criteria.to_vec(), ..Filter::default() };
            let mut shown = arrange(&titles, &filter, BY_TITLE).shown;
            shown.sort_unstable();
            shown
        };
        assert_eq!(shown(&[]), [3]);
        assert_eq!(shown(&[Criterion::VideoGone]), [0, 1]);
        assert_eq!(shown(&[Criterion::Hidden]), [2]);
        assert_eq!(search(titles.iter(), "", 9).1, 1);
        let shelf = crate::app::library_data::Shelf::new(titles.clone());
        assert_eq!(shelf.count(), 1);
        let (_, files) = shelf.facets.iter().find(|(facet, _)| *facet == Facet::Files).unwrap();
        assert_eq!(files[..], [(Criterion::VideoGone, 2), (Criterion::Hidden, 1)]);
    }

    #[test]
    fn titles_sort_without_their_article() {
        let titles = demo::movies();
        let filter = Filter { text: "kestrel".into(), ..Default::default() };
        assert_eq!(names(&titles, &filter, BY_TITLE), ["Kestrel Down", "Kestrel Rising"]);
        let sorted = names(&titles, &Filter::default(), BY_TITLE);
        let position = |name: &str| sorted.iter().position(|title| title == name).unwrap();
        assert!(position("The Salt Cartographer") > position("Paper Lighthouse"));
        assert!(position("Das Haus am Siel") < position("Kestrel Down"));
    }

    #[test]
    fn search_ignores_accents_and_reads_file_names() {
        let titles = demo::movies();
        let found = |text: &str| names(&titles, &Filter { text: text.into(), ..Default::default() }, BY_TITLE);
        assert_eq!(found("FAHRMANN"), ["Der letzte Fährmann"]);
        assert_eq!(found("Nine.Winters.in.Aldgate"), ["Nine Winters in Aldgate"]);
    }

    #[test]
    fn a_gap_keeps_only_titles_with_that_gap() {
        let titles = demo::movies();
        let shown = arrange(&titles, &Filter { gap: Some(Gap::Poster), ..Default::default() }, Order::default()).shown;
        assert!(!shown.is_empty() && shown.len() < titles.len() / 10);
        assert!(shown.iter().all(|index| titles[*index].has(Gap::Poster)));
    }

    #[test]
    fn unknown_values_come_last_in_both_directions() {
        let titles = demo::movies();
        for reversed in [false, true] {
            let order = Order { by: Field::Rating, reversed };
            let shown = arrange(&titles, &Filter::default(), order).shown;
            let ratings: Vec<_> = shown.iter().map(|index| titles[*index].rating()).collect();
            let known = ratings.iter().position(Option::is_none).unwrap();
            assert!(ratings[known..].iter().all(Option::is_none));
            assert!(ratings[..known].is_sorted_by(|a, b| if reversed { a <= b } else { a >= b }));
        }
    }

    #[test]
    fn letters_lead_to_their_first_title() {
        let titles = demo::movies();
        let arranged = arrange(&titles, &Filter::default(), BY_TITLE);
        assert!(arranged.letters.is_sorted());
        for (letter, position) in &arranged.letters {
            assert_eq!(titles[arranged.shown[*position]].letter(Field::Title), *letter);
            assert!(*position == 0 || titles[arranged.shown[position - 1]].letter(Field::Title) != *letter);
        }
        assert_eq!(arrange(&titles, &Filter::default(), Order::default()).letters, []);
    }

    /// Prints the times with `--release -- --nocapture`. The goal is 50 ms for one run in a release build.
    #[test]
    fn five_thousand_titles_are_arranged_fast() {
        let titles = demo::movies();
        let filter = Filter {
            text: "e".into(),
            criteria: vec![
                Criterion::Resolution(Resolution::P1080),
                Criterion::Watched(false),
                Criterion::NoAudio("de".into()),
            ],
            ..Default::default()
        };
        for by in [Field::Added, Field::Title, Field::File, Field::Rating, Field::Gaps] {
            for filter in [&Filter::default(), &filter] {
                let start = Instant::now();
                let shown = arrange(&titles, filter, Order { by, reversed: true }).shown.len();
                println!("{} titles by {by:?}: {shown} shown in {:?}", titles.len(), start.elapsed());
                assert!(start.elapsed().as_millis() < 200, "{by:?}: {:?}", start.elapsed());
            }
        }
    }
}
