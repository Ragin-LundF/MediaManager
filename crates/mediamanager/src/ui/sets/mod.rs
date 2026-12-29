//! Movie sets: all of a library, one with its movies, and its texts.

mod add;
mod edit;
mod overview;
mod set;
mod slots;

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
    /// The titles of all libraries, to notice changes: a movie is not missing wherever it is.
    seen: Vec<Arc<[Title]>>,
    titles: Option<Arc<[Title]>>,
    positions: HashMap<MovieId, usize>,
}

impl Movies {
    /// Whether any library has other titles now.
    fn update(&mut self, library: LibraryId, cx: &App) -> bool {
        let data = LibraryData::global(cx);
        let titles_of = |library| data.shelf(library).map(|shelf| Arc::clone(&shelf.titles));
        let seen: Vec<_> = data.libraries().iter().filter_map(|library| titles_of(library.id)).collect();
        if seen.len() == self.seen.len() && seen.iter().zip(&self.seen).all(|(new, old)| Arc::ptr_eq(new, old)) {
            return false;
        }
        self.seen = seen;
        let titles = titles_of(library);
        let positions = titles.iter().flat_map(|titles| titles.iter()).enumerate();
        self.positions = positions
            .filter_map(|(position, title)| match title.item() {
                ItemRef::Movie(id) if !title.is_gone() => Some((id, position)),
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
