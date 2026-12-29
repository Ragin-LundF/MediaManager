//! Asks the metadata sources: ahead for the next files, and for what the user searches.

use std::collections::hash_map::Entry;
use std::time::Duration;

use gpui_kit::{Context, Task, Window};
use mm_app::SearchQuery;
use mm_domain::scraped::SearchResult;

use super::candidates;
use super::page::MatchPage;
use super::trouble::Trouble;
use crate::app::backend::{self, FileFacts, online};
use crate::app::title::Title;

/// Files whose suggestions are fetched ahead, so that they are there when the file comes.
const AHEAD: usize = 3;
/// `MusicBrainz` answers once a second, and the album on screen needs its answers first.
const MUSIC_AHEAD: usize = 1;
/// Before asking again after too many requests.
const PAUSE: Duration = Duration::from_secs(10);

/// The answer for one file.
pub(super) struct Found {
    pub answer: Answer,
    /// The user searched for something else.
    pub is_own_search: bool,
    _asking: Task<()>,
}

pub(super) enum Answer {
    Waiting,
    Ready(Vec<SearchResult>),
    Failed(Trouble),
}

impl MatchPage {
    pub(super) fn answer(&self) -> Option<&Answer> {
        Some(&self.found.get(&self.queue.current()?)?.answer)
    }

    pub(super) fn results(&self) -> &[SearchResult] {
        match self.answer() {
            Some(Answer::Ready(results)) => &results[..results.len().min(candidates::MOST)],
            _ => &[],
        }
    }

    pub(super) fn trouble(&self) -> Option<&Trouble> {
        match self.answer()? {
            Answer::Failed(trouble) => Some(trouble),
            _ => None,
        }
    }

    /// Asks for the current file and the next ones.
    pub(super) fn prefetch(&mut self, cx: &mut Context<Self>) {
        let ahead = if self.is_music(cx) { MUSIC_AHEAD } else { AHEAD };
        let next: Vec<usize> = self.queue.current().into_iter().chain(self.queue.upcoming()).take(1 + ahead).collect();
        for index in next {
            let item = self.queue.entry(index).title.item();
            if !self.found.contains_key(&index) {
                let asking = backend::suggestions(item, cx);
                self.wait_for(index, false, asking, cx);
            }
            if let Entry::Vacant(facts) = self.facts.entry(index) {
                facts.insert(FileFacts::default());
                let facts = backend::file_facts(item, cx);
                cx.spawn(async move |page, cx| {
                    // Without them only a line is missing.
                    let Ok(facts) = facts.await else { return };
                    let _ = page.update(cx, |page, cx| {
                        page.facts.insert(index, facts);
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    fn wait_for(
        &mut self,
        index: usize,
        is_own_search: bool,
        asking: Task<mm_app::Result<Vec<SearchResult>>>,
        cx: &mut Context<Self>,
    ) {
        let asking = cx.spawn(async move |page, cx| {
            let answer = match asking.await {
                Ok(results) => Answer::Ready(results),
                Err(error) => Answer::Failed(error.into()),
            };
            let is_busy = matches!(answer, Answer::Failed(Trouble::Busy));
            let _ = page.update(cx, |page, cx| {
                if let Some(found) = page.found.get_mut(&index) {
                    found.answer = answer;
                }
                cx.notify();
            });
            if is_busy {
                cx.background_executor().timer(PAUSE).await;
                let _ = page.update(cx, |page, cx| page.ask_again_after_pause(index, cx));
            }
        });
        self.found.insert(index, Found { answer: Answer::Waiting, is_own_search, _asking: asking });
    }

    fn ask_again_after_pause(&mut self, index: usize, cx: &mut Context<Self>) {
        if matches!(self.found.get(&index), Some(Found { answer: Answer::Failed(Trouble::Busy), .. })) {
            self.found.remove(&index);
            self.prefetch(cx);
            cx.notify();
        }
    }

    /// Forgets all failures and asks once more.
    pub(super) fn ask_again(&mut self, cx: &mut Context<Self>) {
        online::try_again();
        self.found.retain(|_, found| !matches!(found.answer, Answer::Failed(_)));
        self.prefetch(cx);
        cx.notify();
    }

    pub(super) fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value().trim().to_owned();
        let Some(index) = self.queue.current() else { return };
        if text.is_empty() {
            self.search.update(cx, |input, cx| input.focus(window, cx));
            return;
        }
        let title = &self.queue.entry(index).title;
        let query = if title.is_music() {
            music_query(&text, title)
        } else {
            query(&text, title.year(), title.runtime_minutes())
        };
        let asking = backend::search(title.item(), query, cx);
        self.wait_for(index, true, asking, cx);
        self.chosen = 0;
        self.focus_page(window, cx);
        cx.notify();
    }
}

/// "Heat 1995" is a title and a year. Without one, the year of the file helps.
fn query(text: &str, year: Option<u16>, runtime_minutes: Option<u32>) -> SearchQuery {
    let words = text.rsplit_once(' ').map(|(title, last)| (title.trim(), last.trim_matches(['(', ')'])));
    let typed = words.filter(|(_, last)| last.len() == 4).and_then(|(title, last)| Some((title, last.parse().ok()?)));
    let next_year = time::OffsetDateTime::now_utc().year() + 1;
    match typed.filter(|(_, year)| (1880..=next_year).contains(&i32::from(*year))) {
        Some((title, year)) => {
            SearchQuery { title: title.to_owned(), year: Some(year), runtime_minutes, ..SearchQuery::default() }
        }
        None => SearchQuery { title: text.to_owned(), year, runtime_minutes, ..SearchQuery::default() },
    }
}

/// "Artist - Album" for an album, or only its name, which is then by the same artist.
fn music_query(text: &str, title: &Title) -> SearchQuery {
    let own = title.artist().map(|(_, name)| name.to_owned());
    let split = own.is_some().then(|| text.split_once(" - ").or_else(|| text.split_once(" – "))).flatten();
    let (artist, name) = split.map_or((own, text), |(artist, name)| (Some(artist.trim().to_owned()), name.trim()));
    SearchQuery { title: name.to_owned(), artist, year: title.year(), ..SearchQuery::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::demo;

    #[test]
    fn an_album_can_be_searched_with_its_artist() {
        let titles = demo::music::music().albums;
        let title = titles.into_iter().next().unwrap();
        let own = title.artist().unwrap().1.to_owned();
        let of = |text| {
            let query = music_query(text, &title);
            (query.artist.unwrap(), query.title)
        };
        assert_eq!(of("Blue Night"), (own, "Blue Night".to_owned()));
        assert_eq!(of("The Foxes - Den 1999"), ("The Foxes".to_owned(), "Den 1999".to_owned()));
        assert_eq!(of("The Foxes – Den"), ("The Foxes".to_owned(), "Den".to_owned()));
    }

    #[test]
    fn a_year_at_the_end_belongs_to_the_search() {
        let of = |text| {
            let query = query(text, Some(2001), Some(90));
            (query.title, query.year)
        };
        assert_eq!(of("Heat 1995"), ("Heat".to_owned(), Some(1995)));
        assert_eq!(of("Heat (1995)"), ("Heat".to_owned(), Some(1995)));
        assert_eq!(of("Heat"), ("Heat".to_owned(), Some(2001)));
        assert_eq!(of("1984"), ("1984".to_owned(), Some(2001)), "a title of its own");
        assert_eq!(of("Blade Runner 2049"), ("Blade Runner 2049".to_owned(), Some(2001)));
    }
}
