//! A show as its shelf: which episodes stand in which season, which are missing, and which share a file.

use std::collections::HashSet;
use std::ops::Range;

use mm_domain::ids::{EpisodeId, ItemRef};
use mm_domain::rows::{AttentionFlag, EpisodeRow};
use time::Date;

/// The season that holds the specials.
pub const SPECIALS: u32 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Present,
    /// There was a file, but it is not where it was.
    Gone,
    /// Aired, and never in the library.
    Missing,
    /// Not aired yet, or nobody knows when.
    Later,
    /// The user does not want to have it.
    Unwanted,
}

/// Nobody can own an episode that has not aired, so it is not missing.
pub fn state_of(episode: &EpisodeRow, today: Date) -> State {
    if episode.has_video() {
        State::Present
    } else if episode.not_collecting {
        State::Unwanted
    } else if episode.attention.contains(&AttentionFlag::MissingVideo) {
        State::Gone
    } else if episode.first_aired.is_some_and(|date| date <= today) {
        State::Missing
    } else {
        State::Later
    }
}

/// One file on the shelf, or the place of one that is not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Several when the file holds several episodes.
    pub episodes: Range<usize>,
    pub state: State,
    pub is_watched: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Season {
    /// `None` for the files whose number nobody knows.
    pub number: Option<u32>,
    pub blocks: Range<usize>,
    /// Episodes, not files.
    pub present: usize,
    pub missing: usize,
    pub watched: usize,
    pub total: usize,
}

impl Season {
    pub fn is_watched(&self) -> bool {
        self.present > 0 && self.watched == self.present
    }
}

#[derive(Debug, Default)]
pub struct Seasons {
    pub episodes: Vec<EpisodeRow>,
    pub blocks: Vec<Block>,
    /// By number; then the specials, then the files without a number.
    pub list: Vec<Season>,
}

impl Seasons {
    pub fn new(episodes: Vec<EpisodeRow>, today: Date) -> Self {
        // The user may give a file the number of a hole; then the hole is filled.
        let present: HashSet<_> = episodes.iter().filter(|row| row.has_video()).filter_map(|row| row.number).collect();
        let is_filled =
            |row: &EpisodeRow| !row.has_video() && row.number.is_some_and(|number| present.contains(&number));
        let mut episodes: Vec<EpisodeRow> = episodes.into_iter().filter(|row| !is_filled(row)).collect();
        episodes.sort_by_key(|row| match row.number.map(|number| number.season) {
            None => (2, 0),
            Some(SPECIALS) => (1, 0),
            Some(season) => (0, season),
        });

        let mut blocks: Vec<Block> = Vec::new();
        let mut seasons: Vec<Season> = Vec::new();
        for (index, row) in episodes.iter().enumerate() {
            let number = row.number.map(|number| number.season);
            let state = state_of(row, today);
            let is_new_season = seasons.last().is_none_or(|season| season.number != number);
            if is_new_season {
                seasons.push(Season { number, blocks: blocks.len()..blocks.len(), ..Season::default() });
            }
            let is_same_file = index > 0 && row.video.is_some() && row.video == episodes[index - 1].video;
            match blocks.last_mut().filter(|_| !is_new_season && is_same_file) {
                Some(block) => {
                    block.episodes.end = index + 1;
                    block.is_watched &= row.watched;
                }
                None => blocks.push(Block { episodes: index..index + 1, state, is_watched: row.watched }),
            }
            let Some(season) = seasons.last_mut() else { continue };
            season.blocks.end = blocks.len();
            season.total += usize::from(state != State::Unwanted);
            season.present += usize::from(state == State::Present);
            season.missing += usize::from(matches!(state, State::Missing | State::Gone));
            season.watched += usize::from(state == State::Present && row.watched);
        }
        Self { episodes, blocks, list: seasons }
    }

    /// The episodes of a block; empty for a place that does not exist.
    pub fn rows(&self, block: usize) -> &[EpisodeRow] {
        self.blocks.get(block).map_or(&[], |block| &self.episodes[block.episodes.clone()])
    }

    pub fn block_of(&self, episode: EpisodeId) -> Option<usize> {
        let index = self.episodes.iter().position(|row| row.id == episode)?;
        Some(self.blocks.partition_point(|block| block.episodes.end <= index))
    }

    pub fn season(&self, number: Option<u32>) -> Option<&Season> {
        self.list.iter().find(|season| season.number == number)
    }

    /// The episodes of these blocks that have a file: the ones an action can change.
    pub fn items(&self, blocks: impl IntoIterator<Item = usize>) -> Vec<ItemRef> {
        let rows = blocks.into_iter().flat_map(|block| self.rows(block)).filter(|row| row.has_video());
        rows.map(|row| ItemRef::Episode(row.id)).collect()
    }

    /// Without the specials, as in the library: hardly anybody has all of them.
    fn counted(&self) -> impl Iterator<Item = &Season> {
        self.list.iter().filter(|season| season.number.is_some_and(|number| number != SPECIALS))
    }

    pub fn season_count(&self) -> usize {
        self.counted().count()
    }

    pub fn sum(&self, count: impl Fn(&Season) -> usize) -> usize {
        self.counted().map(count).sum()
    }

    pub fn missing(&self, today: Date) -> impl Iterator<Item = &EpisodeRow> {
        self.episodes.iter().filter(move |row| {
            let is_special = row.number.is_none_or(|number| number.season == SPECIALS);
            !is_special && matches!(state_of(row, today), State::Missing | State::Gone)
        })
    }

    /// The first episode that was not watched yet, or the first of all.
    pub fn next_to_watch(&self) -> Option<&EpisodeRow> {
        let mut present = self.episodes.iter().filter(|row| row.has_video());
        present.clone().find(|row| !row.watched).or_else(|| present.next())
    }
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::{MediaFileId, ShowId};
    use mm_domain::tv::EpisodeNumber;
    use time::macros::date;

    use super::*;

    const TODAY: Date = date!(2026 - 12 - 28);

    fn row(id: i64, number: Option<(u32, u32)>, has_video: bool, aired: Option<Date>) -> EpisodeRow {
        EpisodeRow {
            id: EpisodeId(id),
            show_id: ShowId(1),
            number: number.map(|(season, episode)| EpisodeNumber { season, episode }),
            title: String::new(),
            first_aired: aired,
            thumb: None,
            resolution: None,
            hdr: Vec::new(),
            video: has_video.then_some(MediaFileId(id)),
            watched: false,
            attention: Vec::new(),
            not_collecting: false,
            name_differs: false,
        }
    }

    #[test]
    fn missing_is_only_what_has_aired() {
        let of = |aired| state_of(&row(1, Some((1, 1)), false, aired), TODAY);
        assert_eq!(of(Some(date!(2018 - 03 - 14))), State::Missing);
        assert_eq!(of(Some(TODAY)), State::Missing, "the library counts the day itself as well");
        assert_eq!(of(Some(date!(2027 - 01 - 21))), State::Later);
        assert_eq!(of(None), State::Later);
        let unwanted = EpisodeRow { not_collecting: true, ..row(1, Some((1, 1)), false, Some(TODAY)) };
        assert_eq!(state_of(&unwanted, TODAY), State::Unwanted);
        assert_eq!(
            Seasons::new(vec![unwanted], TODAY).list[0],
            Season { number: Some(1), blocks: 0..1, ..Season::default() }
        );
        let gone = EpisodeRow { attention: vec![AttentionFlag::MissingVideo], ..row(1, Some((1, 1)), false, None) };
        assert_eq!(state_of(&gone, TODAY), State::Gone);
    }

    #[test]
    fn a_shelf_ends_with_specials_and_unknown_files() {
        let aired = Some(date!(2018 - 03 - 14));
        let in_file = |file, row| EpisodeRow { video: Some(MediaFileId(file)), ..row };
        let rows = vec![
            row(1, Some((0, 1)), false, aired),
            row(2, Some((1, 1)), true, aired),
            in_file(2, row(3, Some((1, 2)), true, aired)),
            row(4, Some((1, 3)), false, aired),
            row(5, Some((2, 1)), true, aired),
            row(6, None, true, None),
        ];
        let shelf = Seasons::new(rows, TODAY);
        let numbers: Vec<_> = shelf.list.iter().map(|season| season.number).collect();
        assert_eq!(numbers, [Some(1), Some(2), Some(0), None]);
        assert_eq!(shelf.list[0].blocks, 0..2, "a double episode is one block");
        assert_eq!((shelf.list[0].present, shelf.list[0].missing, shelf.list[0].total), (2, 1, 3));
        assert_eq!(shelf.items([0]), [ItemRef::Episode(EpisodeId(2)), ItemRef::Episode(EpisodeId(3))]);
        assert_eq!(shelf.items([1]).len(), 0, "nothing can be done with a hole");
        assert_eq!(shelf.block_of(EpisodeId(3)), Some(0));
        assert_eq!(shelf.block_of(EpisodeId(5)), Some(2));
        assert_eq!(shelf.missing(TODAY).count(), 1, "the special does not count");
        assert_eq!((shelf.season_count(), shelf.sum(|season| season.total)), (2, 4));
    }

    #[test]
    fn a_file_with_the_number_of_a_hole_fills_it() {
        let aired = Some(date!(2018 - 03 - 14));
        let rows = vec![row(1, Some((1, 1)), false, aired), row(2, Some((1, 1)), true, None)];
        let shelf = Seasons::new(rows, TODAY);
        assert_eq!((shelf.blocks.len(), shelf.list[0].missing), (1, 0));
    }
}
