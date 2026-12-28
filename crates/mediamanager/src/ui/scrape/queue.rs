//! Which file is next, and what was decided about the others. Knows nothing of the screen or the network.

use gpui_kit::SharedString;
use mm_domain::scraped::SearchResult;

use crate::app::title::{Gap, Title};

#[derive(Debug, Clone, PartialEq)]
pub enum Fate {
    Open,
    Taken(Box<SearchResult>),
    Skipped,
    /// Nobody should ask again.
    Dismissed,
    /// Matched by a job meanwhile.
    Matched,
}

#[derive(Debug)]
pub struct Entry {
    pub title: Title,
    pub fate: Fate,
    /// Why a decision could not be saved; the file is open again.
    pub problem: Option<SharedString>,
    /// Had no title when the queue was made.
    pub was_unknown: bool,
}

#[derive(Debug, Default)]
pub struct Queue {
    entries: Vec<Entry>,
    current: Option<usize>,
    /// What was decided, in this order.
    log: Vec<usize>,
}

impl Queue {
    pub fn new(titles: impl Iterator<Item = Title>) -> Self {
        let entry = |title: Title| {
            let was_unknown = title.has(Gap::Match);
            Entry { title, fate: Fate::Open, problem: None, was_unknown }
        };
        let entries: Vec<Entry> = titles.map(entry).collect();
        let current = (!entries.is_empty()).then_some(0);
        Self { entries, current, log: Vec::new() }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn entry(&self, index: usize) -> &Entry {
        &self.entries[index]
    }

    pub fn entries(&self) -> impl Iterator<Item = (usize, &Entry)> {
        self.entries.iter().enumerate()
    }

    /// `None` when nothing is open.
    pub fn current(&self) -> Option<usize> {
        self.current
    }

    pub fn log(&self) -> &[usize] {
        &self.log
    }

    pub fn open(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|entry| entry.fate == Fate::Open)
    }

    /// The next open ones in the order they will come: first those that failed, then along the list, then from its start.
    pub fn upcoming(&self) -> Vec<usize> {
        let from = self.current.or(self.log.last().copied()).unwrap_or_default();
        let is_next = |index: &usize| self.entries[*index].fate == Fate::Open && self.current != Some(*index);
        let mut next: Vec<usize> = (from..self.entries.len()).chain(0..from).filter(is_next).collect();
        next.sort_by_key(|index| self.entries[*index].problem.is_none());
        next
    }

    /// Decides about the current file and goes on to the next.
    pub fn decide(&mut self, fate: Fate) -> Option<usize> {
        let decided = self.current?;
        let next = self.upcoming().first().copied();
        self.entries[decided].fate = fate;
        self.entries[decided].problem = None;
        self.log.push(decided);
        self.current = next;
        Some(decided)
    }

    fn last(&self) -> Option<usize> {
        self.log.iter().rposition(|index| self.entries[*index].fate != Fate::Matched)
    }

    /// The file that [`Self::undo`] opens.
    pub fn last_decided(&self) -> Option<usize> {
        self.last().map(|place| self.log[place])
    }

    /// Opens the file that the user decided about last.
    pub fn undo(&mut self) -> Option<(usize, Fate)> {
        let place = self.last()?;
        let index = self.log.remove(place);
        let fate = std::mem::replace(&mut self.entries[index].fate, Fate::Open);
        self.current = Some(index);
        Some((index, fate))
    }

    /// A decision could not be saved: the file comes next. What is on screen stays.
    pub fn reopen(&mut self, index: usize, problem: SharedString) {
        let entry = &mut self.entries[index];
        entry.problem = Some(problem);
        entry.fate = Fate::Open;
        self.log.retain(|other| *other != index);
        self.current.get_or_insert(index);
    }

    /// A job matched the file. The one on screen stays: a key pressed right now must not hit another file.
    pub fn matched(&mut self, index: usize, title: Option<Title>) {
        if self.current == Some(index) || self.entries[index].fate != Fate::Open {
            return;
        }
        let entry = &mut self.entries[index];
        entry.fate = Fate::Matched;
        entry.title = title.unwrap_or_else(|| entry.title.clone());
        self.log.push(index);
    }

    /// Goes on without a decision about the current file, because a job made it.
    pub fn leave_matched(&mut self, title: Title) {
        let Some(index) = self.current else { return };
        self.current = self.upcoming().first().copied();
        self.matched(index, Some(title));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::demo;

    fn queue(count: usize) -> Queue {
        Queue::new(demo::movies().into_iter().filter(|title| title.has(Gap::Match)).take(count))
    }

    #[test]
    fn every_file_comes_once_and_undo_brings_it_back() {
        let mut queue = queue(3);
        queue.decide(Fate::Skipped);
        queue.decide(Fate::Dismissed);
        assert_eq!((queue.current(), queue.log()), (Some(2), &[0, 1][..]));
        assert_eq!(queue.undo(), Some((1, Fate::Dismissed)));
        assert_eq!((queue.current(), queue.upcoming()), (Some(1), vec![2]));
        assert_eq!(queue.undo(), Some((0, Fate::Skipped)));
        assert_eq!(queue.undo(), None);
        for _ in 0..3 {
            queue.decide(Fate::Skipped);
        }
        assert_eq!((queue.current(), queue.decide(Fate::Skipped)), (None, None));
    }

    #[test]
    fn a_failure_comes_next_but_never_takes_the_place_of_what_is_on_screen() {
        let mut queue = queue(4);
        queue.decide(Fate::Skipped);
        queue.decide(Fate::Skipped);
        queue.reopen(0, "offline".into());
        assert_eq!((queue.current(), queue.upcoming()), (Some(2), vec![0, 3]));
        queue.decide(Fate::Skipped);
        assert_eq!(queue.current(), Some(0));
        queue.decide(Fate::Skipped);
        queue.decide(Fate::Skipped);
        queue.reopen(1, "offline".into());
        assert_eq!(queue.current(), Some(1), "the queue was empty, so it shows at once");
    }

    #[test]
    fn a_job_does_not_change_the_file_on_screen() {
        let mut queue = queue(3);
        queue.matched(0, None);
        queue.matched(1, None);
        assert_eq!((queue.current(), queue.upcoming()), (Some(0), vec![2]));
        queue.decide(Fate::Skipped);
        assert_eq!(queue.undo().map(|(index, _)| index), Some(0), "only the own decisions are taken back");
    }
}
