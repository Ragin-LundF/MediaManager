//! One show with its seasons and episodes, and editing their data.

use gpui_kit::{App, Window};
use mm_domain::ids::{ItemRef, ShowId};

use crate::ui::shell::{Page, placeholder};

/// B16 replaces this placeholder.
pub fn page(_: ShowId, _: &mut Window, cx: &mut App) -> Page {
    placeholder("tv.title", cx)
}

/// Edits a show, a season or an episode. B16 replaces this placeholder.
pub fn edit_page(_: ItemRef, _: &mut Window, cx: &mut App) -> Page {
    placeholder("tv.edit", cx)
}
