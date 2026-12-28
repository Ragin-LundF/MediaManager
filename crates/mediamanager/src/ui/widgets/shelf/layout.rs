//! Where covers and spines stand. Computed once per width; painting touches only visible rows.

use std::ops::Range;

/// Space between covers.
const GAP: f32 = 20.;

/// How a poster wall divides its width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wall {
    pub columns: usize,
    pub cover_width: f32,
}

impl Wall {
    /// Fits covers of about `wanted` width into `width`, at least two.
    #[expect(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "small")]
    pub fn new(width: f32, wanted: f32) -> Self {
        let columns = ((width + GAP) / (wanted + GAP)).round().max(2.) as usize;
        let cover_width = ((width - GAP * (columns - 1) as f32) / columns as f32).max(1.);
        Self { columns, cover_width }
    }

    /// Cover, board, caption and the space below.
    pub fn row_height(&self) -> f32 {
        self.cover_width * 1.5 + 60.
    }

    pub fn rows(&self, count: usize) -> Vec<Range<usize>> {
        (0..count).step_by(self.columns).map(|start| start..(start + self.columns).min(count)).collect()
    }
}

/// Fills rows of `width` with spines of the given widths, 1 pt apart. A spine wider than a row gets its own.
pub fn shelf_rows(spines: impl Iterator<Item = f32>, width: f32) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let (mut start, mut end, mut used) = (0, 0, 0.);
    for spine in spines {
        if used + spine + 1. > width && end > start {
            rows.push(start..end);
            start = end;
            used = 0.;
        }
        used += spine + 1.;
        end += 1;
    }
    if end > start {
        rows.push(start..end);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_fill_the_width() {
        let wall = Wall::new(1310., 148.);
        assert_eq!(wall.columns, 8);
        assert!((wall.cover_width * 8. + GAP * 7. - 1310.).abs() < 0.01);
        assert_eq!(Wall::new(100., 250.).columns, 2, "never one huge cover");
        assert_eq!(wall.rows(17), [0..8, 8..16, 16..17]);
        assert_eq!(wall.rows(0).len(), 0);
    }

    #[test]
    fn every_spine_stands_in_exactly_one_row() {
        assert_eq!(shelf_rows([30., 30., 30., 90., 200., 20.].into_iter(), 100.), [0..3, 3..4, 4..5, 5..6]);
        assert_eq!(shelf_rows(std::iter::empty(), 100.).len(), 0);
    }
}
