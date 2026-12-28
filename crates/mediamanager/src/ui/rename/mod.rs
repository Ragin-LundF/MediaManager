//! New file names: preview, run, history.

use gpui_kit::{App, Window};
use mm_domain::ids::LibraryId;

use crate::ui::shell::{Page, placeholder};

/// B18 replaces this placeholder.
pub fn page(_: LibraryId, _: &mut Window, cx: &mut App) -> Page {
    placeholder("rename.title", cx)
}

/// B18 replaces this placeholder.
pub fn history_page(_: &mut Window, cx: &mut App) -> Page {
    placeholder("rename.history", cx)
}
