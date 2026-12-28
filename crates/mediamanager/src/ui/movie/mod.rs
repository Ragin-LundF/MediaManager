//! One movie: its opened case, and editing its data.

use gpui_kit::{App, Window};
use mm_domain::ids::MovieId;

use crate::ui::shell::{Page, placeholder};

/// B15 replaces this placeholder.
pub fn page(_: MovieId, _: &mut Window, cx: &mut App) -> Page {
    placeholder("movie.title", cx)
}

/// B15 replaces this placeholder.
pub fn edit_page(_: MovieId, _: &mut Window, cx: &mut App) -> Page {
    placeholder("movie.edit", cx)
}
