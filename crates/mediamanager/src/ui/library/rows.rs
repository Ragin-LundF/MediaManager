//! The rows of a library for one width and look.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{Pixels, Size, px, size};

use crate::app::library_look::Layout;
use crate::app::title::Title;
use crate::ui::widgets::ROW_HEIGHT;
use crate::ui::widgets::shelf::{Wall, shelf_rows, spine_width};

/// Spines, board and the space to the next row.
const SHELF_ROW: f32 = 234.;
/// Space above the first row of spines, besides the room to rise.
pub const SHELF_TOP: f32 = 14.;
/// Space above the first row of covers.
pub const WALL_TOP: f32 = 12.;

pub struct Rows {
    pub layout: Layout,
    width: f32,
    wanted_cover: f32,
    /// Only for the posters.
    pub cover_width: f32,
    /// Positions in the list of shown titles.
    pub ranges: Vec<Range<usize>>,
    pub sizes: Rc<Vec<Size<Pixels>>>,
}

impl Rows {
    pub fn new<'a>(
        titles: impl ExactSizeIterator<Item = &'a Title>,
        layout: Layout,
        width: f32,
        wanted_cover: f32,
    ) -> Self {
        let wall = Wall::new(width, wanted_cover);
        let (ranges, height, first): (Vec<_>, _, _) = match layout {
            Layout::Posters => (wall.rows(titles.len()), wall.row_height(), WALL_TOP),
            Layout::Shelf => (shelf_rows(titles.map(spine_width), width), SHELF_ROW, SHELF_TOP),
            Layout::Table => ((0..titles.len()).map(|index| index..index + 1).collect(), ROW_HEIGHT, 0.),
        };
        // The list takes the width of its parent; only the height counts.
        let mut sizes = vec![size(px(width), px(height)); ranges.len()];
        if let Some(row) = sizes.first_mut() {
            row.height += px(first);
        }
        Self { layout, width, wanted_cover, cover_width: wall.cover_width, ranges, sizes: Rc::new(sizes) }
    }

    /// Whether they are still right for this look.
    #[expect(clippy::float_cmp, reason = "any change counts")]
    pub fn fit(&self, layout: Layout, width: f32, wanted_cover: f32) -> bool {
        self.layout == layout && self.width == width && self.wanted_cover == wanted_cover
    }

    pub fn row_of(&self, position: usize) -> usize {
        self.ranges.partition_point(|row| row.end <= position)
    }

    /// First title of the row that is at `offset` from the top.
    pub fn title_at(&self, offset: Pixels) -> Option<usize> {
        let mut bottom = px(0.);
        let row = self.sizes.iter().position(|size| {
            bottom += size.height;
            bottom > offset
        });
        row.map(|row| self.ranges[row].start)
    }

    /// The title above (`-1`) or below (`1`) `position`, at the same place in its row.
    pub fn step(&self, position: usize, rows: isize) -> usize {
        let row = self.row_of(position);
        let Some(target) = row.checked_add_signed(rows).and_then(|row| self.ranges.get(row)) else { return position };
        (target.start + position - self.ranges[row].start).min(target.end - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::demo;

    #[test]
    fn the_arrow_keys_stay_in_their_column() {
        let titles = demo::movies();
        let rows = Rows::new(titles[..20].iter(), Layout::Posters, 1310., 148.);
        assert_eq!(rows.ranges, [0..8, 8..16, 16..20]);
        assert_eq!(rows.step(3, 1), 11);
        assert_eq!(rows.step(15, 1), 19, "the last row is shorter");
        assert_eq!(rows.step(3, -1), 3);
        assert_eq!(rows.title_at(px(0.)), Some(0));
        assert_eq!(rows.title_at(rows.sizes[0].height), Some(8));
    }

    #[test]
    fn five_thousand_spines_are_placed_fast() {
        let titles = demo::movies();
        let start = std::time::Instant::now();
        let rows = Rows::new(titles.iter(), Layout::Shelf, 1310., 148.);
        assert_eq!(rows.ranges.last().unwrap().end, titles.len());
        assert!(start.elapsed().as_millis() < 50);
    }
}
