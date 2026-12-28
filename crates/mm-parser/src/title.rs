//! Finds where a title ends and the description of the release begins.

use crate::tokens::Token;
use crate::vocabulary::Marker;

/// The words of a name with their markers.
pub struct Words<'a> {
    pub name: &'a str,
    pub tokens: Vec<Token<'a>>,
    pub markers: Vec<Option<Marker>>,
}

impl Words<'_> {
    /// First token after `from` that does not belong to the title. `year` ends every title.
    pub fn title_end(&self, from: usize, year: Option<usize>) -> usize {
        let limit = year.unwrap_or_else(|| self.end_without_group());
        (from..limit).find(|position| self.ends_title(*position, limit, year.is_some())).unwrap_or(limit)
    }

    /// The title from the tokens before `end`, or `None` when they hold none.
    pub fn title(&self, from: usize, end: usize) -> Option<String> {
        let range = from..end.max(from);
        let words = |with_tags: bool| {
            let kept: Vec<_> = range
                .clone()
                .filter(|position| with_tags || !self.tokens[*position].is_tag)
                .filter(|position| self.markers[*position] != Some(Marker::Strong))
                .map(|position| self.tokens[position].text)
                .collect();
            kept.join(" ")
        };
        let starts_with_tag = self.tokens.get(from).is_some_and(|token| token.is_tag);
        let mut title = words(false);
        // "[REC] 2 (2009)": what looks like a tag is the title.
        if starts_with_tag && !title.contains(char::is_alphabetic) {
            title = words(true);
        }
        (!title.is_empty()).then_some(title)
    }

    fn ends_title(&self, position: usize, limit: usize, is_before_year: bool) -> bool {
        let Some(marker) = self.markers[position] else {
            return false;
        };
        if marker == Marker::Strong {
            return true;
        }
        // Weaker markers count only when nothing but markers follows, up to the year, the end or a strong one.
        let mut following = 0;
        for next in &self.markers[position + 1..limit] {
            match next {
                Some(Marker::Strong) => return true,
                Some(_) => following += 1,
                None => return false,
            }
        }
        match marker {
            Marker::Strong | Marker::Weak => true,
            Marker::German => following > 0 || !is_before_year || self.stands_out(position),
            Marker::Ordinary => following > 0 || self.stands_out(position),
        }
    }

    /// Written in capitals while other words are not: `Neues.aus.dem.Reihenhaus.GERMAN.2016`.
    fn stands_out(&self, position: usize) -> bool {
        let has_lowercase = |token: &Token| token.text.contains(char::is_lowercase);
        !has_lowercase(&self.tokens[position]) && self.tokens[..position].iter().any(has_lowercase)
    }

    /// Number of tokens without the release group, the last word in `x264-GROUP`.
    fn end_without_group(&self) -> usize {
        let count = self.tokens.len();
        let Some(last) = self.tokens.last() else {
            return 0;
        };
        let is_group = count > 1
            && self.markers[count - 1].is_none()
            && self.markers[count - 2].is_some()
            && self.name[..last.start].ends_with('-')
            && !self.name[..last.start].ends_with(" -");
        if is_group { count - 1 } else { count }
    }
}
