//! The images of one kind in rows, those of a language below each other. Knows nothing of the screen.

use std::ops::Range;

use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};

#[derive(Debug, PartialEq)]
pub enum Row {
    /// Language and number of images. `None` for images without text.
    Heading(Option<String>, usize),
    /// Above the images inside the music files, with their number.
    InFiles(usize),
    /// Positions in [`Rows::images`].
    Images(Range<usize>),
}

#[derive(Debug, Default)]
pub struct Rows {
    pub rows: Vec<Row>,
    /// Places in the list of all candidates, in the order they are shown.
    pub images: Vec<usize>,
}

impl Rows {
    /// Languages come in the order of their best image: the provider knows which ones the user prefers.
    pub fn new(candidates: &[ArtworkCandidate], kind: ArtworkKind, columns: usize) -> Self {
        let mut groups: Vec<(Option<String>, Vec<usize>)> = Vec::new();
        let mut in_files = Vec::new();
        for (place, candidate) in candidates.iter().enumerate().filter(|(_, candidate)| candidate.kind == kind) {
            if candidate.is_embedded() {
                in_files.push(place);
                continue;
            }
            match groups.iter_mut().find(|(language, _)| *language == candidate.language) {
                Some((_, places)) => places.push(place),
                None => groups.push((candidate.language.clone(), vec![place])),
            }
        }
        let mut all = Self::default();
        let in_files = (!in_files.is_empty()).then_some((Row::InFiles(in_files.len()), in_files));
        let groups = groups.into_iter().map(|(language, places)| (Row::Heading(language, places.len()), places));
        for (heading, places) in in_files.into_iter().chain(groups) {
            let start = all.images.len();
            all.rows.push(heading);
            all.images.extend(places);
            let end = all.images.len();
            all.rows.extend((start..end).step_by(columns).map(|from| Row::Images(from..(from + columns).min(end))));
        }
        all
    }

    /// The row with this image.
    pub fn row_of(&self, image: usize) -> Option<usize> {
        self.rows.iter().position(|row| matches!(row, Row::Images(range) if range.contains(&image)))
    }

    /// The image above or below, as good as the row there allows.
    pub fn beside(&self, image: usize, down: bool) -> Option<usize> {
        let row = self.row_of(image)?;
        let images = |row: &Row| if let Row::Images(range) = row { Some(range.clone()) } else { None };
        let column = image - images(&self.rows[row])?.start;
        let next = if down {
            self.rows[row + 1..].iter().find_map(images)
        } else {
            self.rows[..row].iter().rev().find_map(images)
        }?;
        Some((next.start + column).min(next.end - 1))
    }
}

#[cfg(test)]
mod tests {
    use mm_domain::metadata::Provider;

    use super::*;

    #[test]
    fn arrows_move_between_rows_of_different_length() {
        let image = |kind, language: Option<&str>| ArtworkCandidate {
            kind,
            provider: Provider::Tmdb,
            url: String::new(),
            preview_url: None,
            width: None,
            height: None,
            language: language.map(str::to_owned),
            votes: 0,
        };
        let poster = |language| image(ArtworkKind::Poster, language);
        let all = [
            poster(Some("de")),
            image(ArtworkKind::Fanart, None),
            poster(None),
            poster(Some("de")),
            poster(Some("de")),
            poster(None),
            poster(Some("de")),
        ];
        let rows = Rows::new(&all, ArtworkKind::Poster, 3);
        assert_eq!(
            rows.rows,
            [
                Row::Heading(Some("de".into()), 4),
                Row::Images(0..3),
                Row::Images(3..4),
                Row::Heading(None, 2),
                Row::Images(4..6)
            ]
        );
        assert_eq!(rows.images, [0, 3, 4, 6, 2, 5]);
        assert_eq!(rows.beside(2, true), Some(3), "the row below is shorter");
        assert_eq!(rows.beside(3, true), Some(4), "over a heading");
        assert_eq!(rows.beside(5, false), Some(3));
        assert_eq!((rows.beside(0, false), rows.beside(5, true)), (None, None));
    }
}
