//! How libraries show their titles. Every library remembers its own way; the poster size is the same for all.

use std::collections::HashMap;

use gpui_kit::{App, BorrowAppContext as _, Global};
use mm_domain::ids::{LibraryId, Timestamp};
use mm_domain::library::{Library, LibraryKind};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::columns::{self, Columns};
use super::field::Field;
use super::saved_views::SavedViews;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    #[default]
    Posters,
    Shelf,
    Table,
    Folders,
}

impl Layout {
    pub fn next(self) -> Self {
        match self {
            Self::Posters => Self::Shelf,
            Self::Shelf => Self::Table,
            Self::Table => Self::Folders,
            Self::Folders => Self::Posters,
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
    /// From before the columns were kept per kind; read until the user changes those.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "columns::read_old")]
    pub columns: Option<Vec<Field>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Looks {
    /// Wanted width in points; the wall stretches covers to fill its rows.
    pub cover_width: f32,
    /// For libraries that nobody changed yet.
    #[serde(skip)]
    pub first: LibraryLook,
    #[serde(deserialize_with = "readable_libraries")]
    libraries: HashMap<LibraryId, LibraryLook>,
    /// Table columns, once the user changed them.
    #[serde(deserialize_with = "columns::read")]
    columns: HashMap<LibraryKind, Columns>,
    /// When each library was last read to its end.
    scans: HashMap<LibraryId, Timestamp>,
    pub views: SavedViews,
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

    /// The columns of the table, the same for all libraries of a kind.
    pub fn columns(library: &Library, cx: &App) -> Columns {
        cx.global::<Self>().columns_of(library.id, library.kind)
    }

    fn columns_of(&self, library: LibraryId, kind: LibraryKind) -> Columns {
        let old = || {
            let old = self.libraries.get(&library)?.columns.as_ref()?;
            Some(Columns::of(Field::columns(kind).iter().copied().filter(|field| old.contains(field)).collect()))
        };
        self.columns.get(&kind).cloned().or_else(old).unwrap_or_else(|| Columns::first(kind))
    }

    pub fn change_columns(library: &Library, cx: &mut App, change: impl FnOnce(&mut Columns)) {
        cx.update_global::<Self, _>(|looks, _| {
            let mut columns = looks.columns_of(library.id, library.kind);
            change(&mut columns);
            looks.columns.insert(library.kind, columns);
        });
    }

    pub fn reset_columns(kind: LibraryKind, cx: &mut App) {
        cx.update_global::<Self, _>(|looks, _| looks.columns.insert(kind, Columns::first(kind)));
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
        Self {
            cover_width: 148.,
            first: LibraryLook::default(),
            libraries: HashMap::new(),
            columns: HashMap::new(),
            scans: HashMap::new(),
            views: SavedViews::default(),
        }
    }
}

impl Global for Looks {}

/// Leaves out what cannot be read.
fn readable_libraries<'de, D: Deserializer<'de>>(deserializer: D) -> Result<HashMap<LibraryId, LibraryLook>, D::Error> {
    let libraries: HashMap<String, Value> = HashMap::deserialize(deserializer)?;
    let look = |(id, look): (String, Value)| {
        let look = serde_json::from_value(look)
            .inspect_err(|error| tracing::warn!(%error, "the look of a library is not readable"));
        Some((LibraryId(id.parse().ok()?), look.ok()?))
    };
    Ok(libraries.into_iter().filter_map(look).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_survive_a_restart() {
        let mut looks = Looks { cover_width: 200., ..Default::default() };
        let look = LibraryLook {
            layout: Layout::Folders,
            order: Order::default().choose(Field::Year).choose(Field::Year),
            columns: Some(vec![Field::Size, Field::Year]),
        };
        assert!(look.order.reversed);
        looks.libraries.insert(LibraryId(7), look);
        let columns = looks.columns_of(LibraryId(7), LibraryKind::Movies).shown;
        assert_eq!(columns, [Field::Year, Field::Size], "chosen before they were kept per kind");
        let mut columns = Columns::of(vec![Field::Size, Field::Year]);
        columns.resize(Field::Size, 99.);
        looks.columns.insert(LibraryKind::Movies, columns.clone());
        assert_eq!(looks.columns_of(LibraryId(7), LibraryKind::Movies), columns);
        let json = serde_json::to_string(&looks).unwrap();
        assert_eq!(serde_json::from_str::<Looks>(&json).unwrap(), looks);
    }

    #[test]
    fn columns_nobody_knows_do_not_cost_the_looks() {
        let json = r#"{
            "cover_width": 200.0,
            "libraries": {"7": {"layout": "table", "columns": ["year", "from_the_future"]}},
            "columns": {
                "movies": {
                    "shown": ["size", "from_the_future", "seasons", "size", "year", null],
                    "widths": {"size": null, "year": 1e9, "from_the_future": 80.0}
                },
                "music": {"shown": ["year"]}
            }
        }"#;
        let looks: Looks = serde_json::from_str(json).unwrap();
        assert!((looks.cover_width - 200.).abs() < 0.1);
        assert_eq!(looks.libraries[&LibraryId(7)].columns, Some(vec![Field::Year]));
        let columns = looks.columns_of(LibraryId(7), LibraryKind::Movies);
        assert_eq!(columns.shown, [Field::Size, Field::Year]);
        assert_eq!((columns.width(Field::Size), columns.width(Field::Year)), (None, Some(1200.)));
    }
}
