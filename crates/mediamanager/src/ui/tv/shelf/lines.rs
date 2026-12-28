//! The lines of the show page for one width. The page draws only those in sight.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{Pixels, Size, px, size};

use super::super::seasons::Seasons;
use crate::ui::widgets::shelf::shelf_rows;

pub const BLOCK_WIDTH: f32 = 43.;
pub const BLOCK_HEIGHT: f32 = 62.;
pub const BLOCK_GAP: f32 = 3.;
/// Room above the blocks to rise.
pub const RISE: f32 = 9.;
/// Between the edge of a board and its first block.
pub const INSET: f32 = 6.;

const HEADING: f32 = 34.;
const BELOW_ROW: f32 = 8.;
const BELOW_SEASON: f32 = 18.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// Poster, title and plot of the show.
    Head,
    /// Place in [`Seasons::seasons`].
    Season(usize),
    /// Blocks that stand on the same board.
    Blocks(Range<usize>),
}

pub struct Lines {
    fits: (f32, f32, f32),
    pub list: Vec<Line>,
    pub sizes: Rc<Vec<Size<Pixels>>>,
}

impl Lines {
    /// `width` is that of the boards. `head` and `board` are the heights of the first line and of a board.
    pub fn new(seasons: &Seasons, width: f32, head: f32, board: f32) -> Self {
        let mut lines = vec![Line::Head];
        let mut heights = vec![head];
        for (index, season) in seasons.list.iter().enumerate() {
            lines.push(Line::Season(index));
            heights.push(HEADING);
            let widths = season.blocks.clone().map(|block| width_of(seasons.rows(block).len()) + BLOCK_GAP - 1.);
            for row in shelf_rows(widths, width - 2. * INSET + BLOCK_GAP) {
                lines.push(Line::Blocks(season.blocks.start + row.start..season.blocks.start + row.end));
                heights.push(RISE + BLOCK_HEIGHT + board + BELOW_ROW);
            }
            if let Some(last) = heights.last_mut() {
                *last += BELOW_SEASON - BELOW_ROW;
            }
        }
        let sizes = Rc::new(heights.into_iter().map(|height| size(px(width), px(height))).collect());
        Self { fits: (width, head, board), list: lines, sizes }
    }

    /// Whether they are still right for this look.
    pub fn fit(&self, width: f32, head: f32, board: f32) -> bool {
        self.fits == (width, head, board)
    }

    pub fn line_of(&self, block: usize) -> Option<usize> {
        self.list.iter().position(|line| matches!(line, Line::Blocks(blocks) if blocks.contains(&block)))
    }

    /// The block above (`-1`) or below (`1`), at the same place on its board.
    pub fn step(&self, block: usize, rows: isize) -> usize {
        let boards: Vec<&Range<usize>> = self.list.iter().filter_map(|line| line.blocks()).collect();
        let Some(from) = boards.iter().position(|blocks| blocks.contains(&block)) else { return block };
        let Some(to) = from.checked_add_signed(rows).and_then(|to| boards.get(to)) else { return block };
        (to.start + block - boards[from].start).min(to.end - 1)
    }
}

impl Line {
    fn blocks(&self) -> Option<&Range<usize>> {
        if let Self::Blocks(blocks) = self { Some(blocks) } else { None }
    }
}

/// A file with two episodes is as wide as two blocks.
#[expect(clippy::cast_precision_loss, reason = "a handful of episodes")]
pub fn width_of(episodes: usize) -> f32 {
    (BLOCK_WIDTH + BLOCK_GAP) * episodes as f32 - BLOCK_GAP
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::{EpisodeId, ShowId};
    use mm_domain::rows::EpisodeRow;
    use mm_domain::tv::EpisodeNumber;
    use time::macros::date;

    use super::*;

    /// `counts` are the episodes per season.
    fn seasons(counts: &[u32]) -> Seasons {
        let numbers = (1..).zip(counts).flat_map(|(season, count)| (1..=*count).map(move |episode| (season, episode)));
        let rows = numbers.map(|(season, episode)| EpisodeRow {
            id: EpisodeId(i64::from(season * 10_000 + episode)),
            show_id: ShowId(1),
            number: Some(EpisodeNumber { season, episode }),
            title: String::new(),
            first_aired: None,
            thumb: None,
            resolution: None,
            hdr: Vec::new(),
            video: None,
            watched: false,
            attention: Vec::new(),
            not_collecting: false,
            name_differs: false,
        });
        Seasons::new(rows.collect(), date!(2026 - 12 - 28))
    }

    #[test]
    fn a_long_season_goes_on_on_the_next_board() {
        // Ten blocks of 43 with gaps of 3 between them, and the space at both ends.
        let lines = Lines::new(&seasons(&[12, 3]), 469., 200., 8.);
        let expected = [
            Line::Head,
            Line::Season(0),
            Line::Blocks(0..10),
            Line::Blocks(10..12),
            Line::Season(1),
            Line::Blocks(12..15),
        ];
        assert_eq!(lines.list, expected);
        assert_eq!(Lines::new(&seasons(&[12]), 468., 200., 8.).list[2], Line::Blocks(0..9));
        assert_eq!(lines.step(3, 1), 11, "the next board is shorter");
        assert_eq!(lines.step(11, 1), 13, "and goes on in the next season");
        assert_eq!(lines.step(1, -1), 1);
        assert_eq!(lines.line_of(12), Some(5));
    }

    #[test]
    fn a_show_with_thousands_of_episodes_is_laid_out_fast() {
        let start = std::time::Instant::now();
        let lines = Lines::new(&seasons(&[3000; 4]), 1004., 200., 8.);
        assert!(lines.list.len() > 500);
        assert!(start.elapsed().as_millis() < 200, "{:?}", start.elapsed());
    }
}
