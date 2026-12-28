//! Filters with search and order that the user saved under a name. Kept with the looks, per library, as genres and tags
//! differ between them.

use std::collections::HashMap;

use gpui_kit::{App, BorrowAppContext as _};
use mm_domain::ids::LibraryId;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::arrange::Filter;
use super::library_look::{Looks, Order};
use super::route::{Route, Show};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedView {
    pub name: String,
    pub filter: Filter,
    pub order: Order,
}

impl SavedView {
    /// Shows it, from any page.
    pub fn route(&self, library: LibraryId) -> Route {
        let Filter { gap, text, criteria } = self.filter.clone();
        Route::Library { id: library, show: Some(Show { gap, text, criteria, order: Some(self.order) }) }
    }
}

/// By name, without regard to case. A name is there once per library.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(transparent)]
pub struct SavedViews(HashMap<LibraryId, Vec<SavedView>>);

impl SavedViews {
    pub fn of(library: LibraryId, cx: &App) -> &[SavedView] {
        cx.global::<Looks>().views.0.get(&library).map_or(&[], Vec::as_slice)
    }

    /// Replaces the one called `old`, and any other with the new name.
    pub fn save(library: LibraryId, view: SavedView, old: Option<&str>, cx: &mut App) {
        cx.update_global::<Looks, _>(|looks, _| {
            let views = looks.views.0.entry(library).or_default();
            views.retain(|known| Some(known.name.as_str()) != old && !is_same(&known.name, &view.name));
            views.push(view);
            views.sort_by_cached_key(|view| view.name.to_lowercase());
        });
    }

    pub fn remove(library: LibraryId, name: &str, cx: &mut App) {
        cx.update_global::<Looks, _>(|looks, _| {
            if let Some(views) = looks.views.0.get_mut(&library) {
                views.retain(|view| view.name != name);
            }
        });
    }
}

pub fn is_same(name: &str, other: &str) -> bool {
    name.to_lowercase() == other.to_lowercase()
}

/// Leaves out what cannot be read, such as a view of a newer version. Without one of its filters it would show more than
/// its name says.
impl<'de> Deserialize<'de> for SavedViews {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let Value::Object(libraries) = Value::deserialize(deserializer)? else { return Ok(Self::default()) };
        let read = |view| {
            serde_json::from_value(view)
                .inspect_err(|error| tracing::warn!(%error, "a saved view is not readable"))
                .ok()
        };
        let libraries = libraries.into_iter().filter_map(|(id, views)| {
            let Value::Array(views) = views else { return None };
            Some((LibraryId(id.parse().ok()?), views.into_iter().filter_map(read).collect()))
        });
        Ok(Self(libraries.collect()))
    }
}

#[cfg(test)]
mod tests {
    use mm_domain::release::{MediaSource, Resolution};
    use mm_domain::streams::HdrFormat;

    use super::*;
    use crate::app::criteria::Criterion;
    use crate::app::field::Field;
    use crate::app::title::Gap;

    fn view(name: &str) -> SavedView {
        let criteria = vec![
            Criterion::Watched(false),
            Criterion::Genre("Science Fiction".to_owned()),
            Criterion::Decade(1980),
            Criterion::Resolution(Resolution::P2160),
            Criterion::Hdr(HdrFormat::DolbyVision),
            Criterion::Source(MediaSource::Dvd),
            Criterion::Hidden,
        ];
        let filter = Filter { gap: Some(Gap::Poster), text: "blade".to_owned(), criteria };
        SavedView { name: name.to_owned(), filter, order: Order { by: Field::Rating, reversed: true } }
    }

    #[test]
    fn views_survive_a_restart_and_a_broken_one_harms_no_other() {
        let views = SavedViews(HashMap::from([(LibraryId(7), vec![view("a"), view("b")])]));
        let mut json = serde_json::to_value(&views).unwrap();
        assert_eq!(serde_json::from_value::<SavedViews>(json.clone()).unwrap(), views);

        json["7"][0]["filter"]["criteria"][0] = serde_json::json!({ "from_the_future": 1 });
        json["x"] = serde_json::json!(3);
        let read: SavedViews = serde_json::from_value(json).unwrap();
        assert_eq!(read, SavedViews(HashMap::from([(LibraryId(7), vec![view("b")])])));
        assert_eq!(serde_json::from_str::<SavedViews>("[]").unwrap(), SavedViews::default());
    }
}
