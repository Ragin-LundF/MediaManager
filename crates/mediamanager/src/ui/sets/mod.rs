//! Movie sets: all of a library, one with its movies, and its texts.

mod add;
mod edit;
mod overview;
mod set;

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{App, Hsla};
use mm_domain::ids::{ItemRef, LibraryId, MovieId};

pub use edit::page as edit_page;
pub use overview::page;
pub use set::page as set_page;

use crate::app::i18n::{number, t, tr};
use crate::app::library_data::LibraryData;
use crate::app::title::Title;
use crate::ui::theme::theme;

/// The movies of a library by their id.
#[derive(Default)]
struct Movies {
    titles: Option<Arc<[Title]>>,
    positions: HashMap<MovieId, usize>,
}

impl Movies {
    /// Whether the library has other titles now.
    fn update(&mut self, library: LibraryId, cx: &App) -> bool {
        let titles = LibraryData::global(cx).shelf(library).map(|shelf| Arc::clone(&shelf.titles));
        let is_same = match (&titles, &self.titles) {
            (Some(new), Some(old)) => Arc::ptr_eq(new, old),
            (None, None) => true,
            _ => false,
        };
        if is_same {
            return false;
        }
        let positions = titles.iter().flat_map(|titles| titles.iter()).enumerate();
        self.positions = positions
            .filter_map(|(position, title)| match title.item() {
                ItemRef::Movie(id) => Some((id, position)),
                _ => None,
            })
            .collect();
        self.titles = titles;
        true
    }

    fn get(&self, id: MovieId) -> Option<&Title> {
        self.titles.as_ref()?.get(*self.positions.get(&id)?)
    }
}

fn color(library: LibraryId, cx: &App) -> Hsla {
    let name = LibraryData::global(cx).library(library).map_or_default(|library| library.color.clone());
    theme(cx).library_color(&name)
}

fn count_text(count: usize) -> String {
    match count {
        1 => t("sets.one_movie").to_owned(),
        _ => tr("sets.movies", &[("n", &number(count))]),
    }
}
