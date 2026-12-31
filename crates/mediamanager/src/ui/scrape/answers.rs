//! Asks the metadata sources: ahead for the next files, and for what the user searches.

use std::collections::hash_map::Entry;
use std::time::Duration;

use gpui_kit::{Context, Task};
use mm_app::{SearchQuery, SearchStep};
use mm_domain::scraped::SearchResult;

use super::candidates;
use super::page::MatchPage;
use super::progress::Progress;
use super::trouble::Trouble;
use crate::app::backend::{self, Asking, FileFacts, online};

/// Files whose suggestions are fetched ahead, so that they are there when the file comes.
const AHEAD: usize = 3;
/// `MusicBrainz` answers once a second, and the album on screen needs its answers first.
const MUSIC_AHEAD: usize = 1;
/// Before asking again after too many requests.
const PAUSE: Duration = Duration::from_secs(10);

/// The answer for one file.
pub(super) struct Found {
    pub answer: Answer,
    /// The results are there, but their tracks are still being compared.
    pub is_comparing: bool,
    /// What the user searched for instead.
    pub own_search: Option<SearchQuery>,
    pub progress: Progress,
    _asking: Task<()>,
    _listening: Task<()>,
}

pub(super) enum Answer {
    Waiting,
    Ready(Vec<SearchResult>),
    Failed(Trouble),
}

impl Found {
    /// Shows these before the answer is complete, after those that are there already.
    fn add_early(&mut self, results: Vec<SearchResult>) {
        let is_open = self.is_comparing || matches!(self.answer, Answer::Waiting);
        if results.is_empty() || !is_open {
            return;
        }
        let shown = std::mem::replace(&mut self.answer, Answer::Waiting);
        self.answer = Answer::Ready(keep_order(shown.into_results(), results));
        self.is_comparing = true;
    }

    fn finish(&mut self, answer: Answer) {
        self.is_comparing = false;
        let shown = std::mem::replace(&mut self.answer, Answer::Waiting).into_results();
        self.answer = match answer {
            Answer::Ready(results) => Answer::Ready(keep_order(shown, results)),
            // Better without a word about their tracks than not at all.
            Answer::Failed(_) if !shown.is_empty() => Answer::Ready(shown),
            answer => answer,
        };
    }
}

impl Answer {
    fn into_results(self) -> Vec<SearchResult> {
        if let Self::Ready(results) = self { results } else { Vec::new() }
    }
}

/// The user may be about to take one, so nothing that is shown moves or goes.
fn keep_order(shown: Vec<SearchResult>, mut new: Vec<SearchResult>) -> Vec<SearchResult> {
    let mut results: Vec<SearchResult> = shown
        .into_iter()
        .map(|old| match new.iter().position(|result| result.id == old.id) {
            Some(place) => new.remove(place),
            None => old,
        })
        .collect();
    results.extend(new);
    results
}

impl MatchPage {
    pub(super) fn is_comparing(&self, index: usize) -> bool {
        self.found.get(&index).is_some_and(|found| found.is_comparing)
    }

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
                self.wait_for(index, None, asking, cx);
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
        own_search: Option<SearchQuery>,
        Asking { answer: asking, steps }: Asking,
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
                    found.finish(answer);
                }
                cx.notify();
            });
            if is_busy {
                cx.background_executor().timer(PAUSE).await;
                let _ = page.update(cx, |page, cx| page.ask_again_after_pause(index, cx));
            }
        });
        let listening = cx.spawn(async move |page, cx| {
            while let Ok(step) = steps.recv().await {
                let _ = page.update(cx, |page, cx| {
                    if let Some(found) = page.found.get_mut(&index) {
                        match step {
                            SearchStep::Results(results) => found.add_early(results),
                            step => found.progress.add(step),
                        }
                        cx.notify();
                    }
                });
            }
        });
        let found = Found {
            answer: Answer::Waiting,
            is_comparing: false,
            own_search,
            progress: Progress::default(),
            _asking: asking,
            _listening: listening,
        };
        self.found.insert(index, found);
    }

    fn ask_again_after_pause(&mut self, index: usize, cx: &mut Context<Self>) {
        if matches!(self.found.get(&index), Some(Found { answer: Answer::Failed(Trouble::Busy), .. })) {
            self.repeat(index, cx);
            self.prefetch(cx);
            cx.notify();
        }
    }

    /// Asks for what the user searched, or lets [`Self::prefetch`] ask.
    fn repeat(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(query) = self.found.remove(&index).and_then(|found| found.own_search) {
            self.search_for(index, query, cx);
        }
    }

    pub(super) fn search_for(&mut self, index: usize, query: SearchQuery, cx: &mut Context<Self>) {
        let asking = backend::search(self.queue.entry(index).title.item(), query.clone(), cx);
        self.wait_for(index, Some(query), asking, cx);
    }

    /// Forgets all failures and asks once more.
    pub(super) fn ask_again(&mut self, cx: &mut Context<Self>) {
        online::try_again();
        let failed = self.found.iter().filter(|(_, found)| matches!(found.answer, Answer::Failed(_)));
        let failed: Vec<usize> = failed.map(|(index, _)| *index).collect();
        for index in failed {
            self.repeat(index, cx);
        }
        self.prefetch(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use mm_app::ProviderError;
    use mm_domain::metadata::{ExternalId, Provider};

    use super::*;

    fn results(names: &[(&str, f32)]) -> Vec<SearchResult> {
        let result = |(name, score): &(&str, f32)| SearchResult {
            id: ExternalId { provider: Provider::MusicBrainzReleaseGroup, value: (*name).to_owned() },
            title: (*name).to_owned(),
            original_title: None,
            year: None,
            overview: None,
            poster_url: None,
            score: *score,
            reasons: Vec::new(),
            music: None,
        };
        names.iter().map(result).collect()
    }

    fn found() -> Found {
        Found {
            answer: Answer::Waiting,
            is_comparing: false,
            own_search: None,
            progress: Progress::default(),
            _asking: Task::ready(()),
            _listening: Task::ready(()),
        }
    }

    fn shown(found: &Found) -> Vec<(&str, f32)> {
        let Answer::Ready(results) = &found.answer else { return Vec::new() };
        results.iter().map(|result| (result.title.as_str(), result.score)).collect()
    }

    #[test]
    fn what_is_shown_early_stays_in_its_place() {
        let mut found = found();
        found.add_early(results(&[("doubt", 0.1)]));
        found.add_early(results(&[("one", 0.9), ("two", 0.8)]));
        assert!(found.is_comparing);
        found.finish(Answer::Ready(results(&[("two", 0.8), ("new", 0.75), ("one", 0.7)])));
        assert_eq!(shown(&found), [("doubt", 0.1), ("one", 0.7), ("two", 0.8), ("new", 0.75)]);
        assert!(!found.is_comparing);
        found.add_early(results(&[("late", 1.)]));
        assert_eq!(shown(&found).len(), 4, "the answer is complete");
    }

    #[test]
    fn a_failure_takes_nothing_away_that_is_shown() {
        let failed = || Answer::Failed(mm_app::Error::Provider(ProviderError::Offline).into());
        let mut early = found();
        early.add_early(results(&[("one", 0.9)]));
        early.finish(failed());
        assert_eq!(shown(&early), [("one", 0.9)]);
        let mut nothing = found();
        nothing.finish(failed());
        assert!(matches!(nothing.answer, Answer::Failed(_)));
    }
}
