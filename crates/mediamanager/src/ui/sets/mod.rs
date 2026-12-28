//! Movie sets.

use gpui_kit::{App, Window};
use mm_domain::ids::LibraryId;

use crate::ui::shell::{Page, placeholder};

/// B15 replaces this placeholder.
pub fn page(_: LibraryId, _: &mut Window, cx: &mut App) -> Page {
    placeholder("sets.title", cx)
}
