//! New file names: preview, run, history.

use gpui_kit::{App, Window};
use mm_domain::ids::{ItemRef, LibraryId};

use crate::ui::shell::{Page, placeholder};

/// For the given titles, or for all that need it. B18 replaces this placeholder.
pub fn page(_: LibraryId, _: Option<&[ItemRef]>, _: &mut Window, cx: &mut App) -> Page {
    placeholder("rename.title", cx)
}

/// B18 replaces this placeholder.
pub fn history_page(_: &mut Window, cx: &mut App) -> Page {
    placeholder("rename.history", cx)
}
