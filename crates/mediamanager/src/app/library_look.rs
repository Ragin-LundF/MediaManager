//! How libraries show their titles. Every library remembers its own way; the poster size is the same for all.

use std::collections::HashMap;

use gpui_kit::{App, BorrowAppContext as _, Global};
use mm_domain::ids::{LibraryId, Timestamp};
use mm_domain::library::LibraryKind;
use serde::{Deserialize, Serialize};

use super::field::Field;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    #[default]
    Posters,
    Shelf,
    Table,
}

impl Layout {
    pub fn next(self) -> Self {
        match self {
            Self::Posters => Self::Shelf,
            Self::Shelf => Self::Table,
            Self::Table => Self::Posters,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub by: Field,
    /// Against the natural direction of the field.
    pub reversed: bool,
}

impl Default for Order {
    fn default() -> Self {
        Self { by: Field::Added, reversed: false }
    }
}

impl Order {
    /// The order after a click on `field`: a second click turns it around.
    pub fn choose(self, field: Field) -> Self {
        Self { by: field, reversed: self.by == field && !self.reversed }
    }
}

/// How one library is shown.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryLook {
    pub layout: Layout,
    pub order: Order,
    /// Table columns after the title; `None` until the user chooses.
    pub columns: Option<Vec<Field>>,
}

impl LibraryLook {
    pub fn columns(&self, kind: LibraryKind) -> Vec<Field> {
        let all = Field::columns(kind).iter().copied();
        match &self.columns {
            Some(columns) => all.filter(|field| columns.contains(field)).collect(),
            None => all.filter(|field| field.is_shown_at_first()).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Looks {
    /// Wanted width in points; the wall stretches covers to fill its rows.
    pub cover_width: f32,
    /// For libraries that nobody changed yet.
    #[serde(skip)]
    pub first: LibraryLook,
    libraries: HashMap<LibraryId, LibraryLook>,
    /// When each library was last read to its end.
    scans: HashMap<LibraryId, Timestamp>,
}

impl Looks {
    pub const MIN_COVER: f32 = 92.;
    pub const MAX_COVER: f32 = 250.;

    pub fn of(library: LibraryId, cx: &App) -> &LibraryLook {
        let looks = cx.global::<Self>();
        looks.libraries.get(&library).unwrap_or(&looks.first)
    }

    pub fn change(library: LibraryId, cx: &mut App, change: impl FnOnce(&mut LibraryLook)) {
        cx.update_global::<Self, _>(|looks, _| {
            change(looks.libraries.entry(library).or_insert_with(|| looks.first.clone()));
        });
    }

    pub fn last_scan(library: LibraryId, cx: &App) -> Option<Timestamp> {
        cx.global::<Self>().scans.get(&library).copied()
    }

    pub fn note_scan(library: LibraryId, at: Timestamp, cx: &mut App) {
        cx.update_global::<Self, _>(|looks, _| looks.scans.insert(library, at));
    }

    pub fn resize(&mut self, by: f32) {
        self.cover_width = (self.cover_width + by).clamp(Self::MIN_COVER, Self::MAX_COVER);
    }
}

impl Default for Looks {
    fn default() -> Self {
        Self { cover_width: 148., first: LibraryLook::default(), libraries: HashMap::new(), scans: HashMap::new() }
    }
}

impl Global for Looks {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_survive_a_restart() {
        let mut looks = Looks { cover_width: 200., ..Default::default() };
        let look = LibraryLook {
            layout: Layout::Table,
            order: Order::default().choose(Field::Year).choose(Field::Year),
            columns: Some(vec![Field::Size, Field::Year]),
        };
        assert!(look.order.reversed);
        assert_eq!(look.columns(LibraryKind::Movies), [Field::Year, Field::Size], "in the order of the table");
        looks.libraries.insert(LibraryId(7), look);
        let json = serde_json::to_string(&looks).unwrap();
        assert_eq!(serde_json::from_str::<Looks>(&json).unwrap(), looks);
    }
}
