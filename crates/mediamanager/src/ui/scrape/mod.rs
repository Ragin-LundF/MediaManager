//! Matching files that nobody recognised yet.

use gpui_kit::{App, Window};
use mm_domain::ids::LibraryId;

use crate::ui::shell::{Page, placeholder};

/// B17 replaces this placeholder.
pub fn page(_: LibraryId, _: &mut Window, cx: &mut App) -> Page {
    placeholder("match.title", cx)
}
