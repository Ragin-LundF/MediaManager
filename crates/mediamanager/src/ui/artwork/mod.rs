//! Choosing images for a title.

use gpui_kit::{App, Window};
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::ItemRef;

use crate::ui::shell::{Page, placeholder};

/// B17 replaces this placeholder.
pub fn page(_: ItemRef, _: ArtworkKind, _: &mut Window, cx: &mut App) -> Page {
    placeholder("artwork.title", cx)
}
