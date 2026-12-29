//! Which columns the table of titles has, in which order and how wide.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::field::Field;
use super::listing::Listing;

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Columns {
    /// After the title, in the order of the table.
    pub shown: Vec<Field>,
    /// In points, for columns the user has pulled.
    widths: HashMap<Field, f32>,
}

impl Columns {
    const MIN: f32 = 44.;
    const MAX: f32 = 1200.;
    /// Room for the gaps of movies and series.
    const ALL_GAPS: f32 = 154.;
    /// What it was before there were damaged videos.
    const FORMER_GAPS: f32 = 132.;

    pub fn first(listing: Listing) -> Self {
        let mut first = Self::of(
            Field::columns(listing).iter().copied().filter(|field| field.is_shown_at_first(listing)).collect(),
        );
        if listing == Listing::Mixed {
            first.resize(Field::Gaps, Self::ALL_GAPS);
        }
        first
    }

    pub fn of(shown: Vec<Field>) -> Self {
        Self { shown, widths: HashMap::new() }
    }

    pub fn width(&self, field: Field) -> Option<f32> {
        self.widths.get(&field).copied()
    }

    pub fn resize(&mut self, field: Field, width: f32) {
        if width.is_finite() {
            self.widths.insert(field, width.clamp(Self::MIN, Self::MAX));
        }
    }

    /// The title comes before all others.
    pub fn is_before(&self, field: Field, other: Field) -> bool {
        let place = |field| self.shown.iter().position(|shown| *shown == field);
        place(field) < place(other)
    }

    /// Hides a column, or shows it again before those that come after it at first.
    pub fn toggle(&mut self, field: Field, listing: Listing) {
        if self.shown.contains(&field) {
            self.shown.retain(|shown| *shown != field);
            return;
        }
        let place = |field: &Field| Field::columns(listing).iter().position(|known| known == field);
        let at = self.shown.iter().position(|shown| place(shown) > place(&field));
        self.shown.insert(at.unwrap_or(self.shown.len()), field);
    }

    /// Takes a column to the place of another one, which makes room.
    pub fn move_to(&mut self, field: Field, target: Field) {
        let place = |field| self.shown.iter().position(|shown| *shown == field);
        if let (Some(from), Some(to)) = (place(field), place(target)) {
            let field = self.shown.remove(from);
            self.shown.insert(to, field);
        }
    }

    /// The column beside `field`.
    pub fn beside(&self, field: Field, by: isize) -> Option<Field> {
        let place = self.shown.iter().position(|shown| *shown == field)?;
        self.shown.get(place.checked_add_signed(by)?).copied()
    }
}

/// The stored columns of each listing. What this version does not know is left out, so that it never costs all the looks.
pub fn read<'de, D: Deserializer<'de>>(from: D) -> Result<HashMap<Listing, Columns>, D::Error> {
    let kinds = Value::deserialize(from)?;
    let kinds = kinds.as_object().into_iter().flatten();
    Ok(kinds.filter_map(|(kind, stored)| Some((known(kind)?, read_columns(known(kind)?, stored)))).collect())
}

fn read_columns(listing: Listing, stored: &Value) -> Columns {
    let mut columns = Columns::default();
    for field in fields(&stored["shown"]) {
        if Field::columns(listing).contains(&field) && !columns.shown.contains(&field) {
            columns.shown.push(field);
        }
    }
    for (field, width) in stored["widths"].as_object().into_iter().flatten() {
        if let (Some(field), Some(width)) = (known(field), width.as_f64()) {
            #[expect(clippy::cast_possible_truncation, reason = "a width in points")]
            columns.resize(field, width as f32);
        }
    }
    // It was stored with every change of a column, so most likely nobody chose it.
    if listing == Listing::Mixed && columns.width(Field::Gaps) == Some(Columns::FORMER_GAPS) {
        columns.resize(Field::Gaps, Columns::ALL_GAPS);
    }
    columns
}

/// A list of columns from before they were kept per kind.
pub fn read_old<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Vec<Field>>, D::Error> {
    let stored = Value::deserialize(from)?;
    Ok(stored.is_array().then(|| fields(&stored)))
}

fn fields(stored: &Value) -> Vec<Field> {
    stored.as_array().into_iter().flatten().filter_map(|field| known(field.as_str()?)).collect()
}

fn known<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_value(Value::from(name)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_move_and_come_back_where_they_belong() {
        let mut columns = Columns::of(vec![Field::Year, Field::Resolution, Field::Rating, Field::Size]);
        columns.move_to(Field::Year, Field::Rating);
        assert_eq!(columns.shown, [Field::Resolution, Field::Rating, Field::Year, Field::Size]);
        columns.move_to(Field::Size, Field::Resolution);
        assert_eq!(columns.shown, [Field::Size, Field::Resolution, Field::Rating, Field::Year]);
        assert_eq!((columns.beside(Field::Size, -1), columns.beside(Field::Size, 1)), (None, Some(Field::Resolution)));

        columns = Columns::of(vec![Field::Year, Field::Rating]);
        columns.toggle(Field::Codec, Listing::Movies);
        columns.toggle(Field::Size, Listing::Movies);
        columns.toggle(Field::Year, Listing::Movies);
        assert_eq!(columns.shown, [Field::Codec, Field::Rating, Field::Size]);
        columns.resize(Field::Codec, 3.);
        assert_eq!(columns.width(Field::Codec), Some(Columns::MIN));
    }

    #[test]
    fn the_first_width_of_an_older_version_grows_with_the_gaps() {
        let read = |width: u32| read_columns(Listing::Mixed, &serde_json::json!({"widths": {"gaps": width}}));
        assert_eq!(read(132).width(Field::Gaps), Columns::first(Listing::Mixed).width(Field::Gaps));
        assert_eq!(read(90).width(Field::Gaps), Some(90.), "chosen by the user");
    }
}
