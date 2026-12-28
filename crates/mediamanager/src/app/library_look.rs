//! How libraries show their titles: the same for all of them.

use gpui_kit::Global;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    #[default]
    Posters,
    Shelf,
    Table,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LibraryLook {
    pub layout: Layout,
    /// Wanted width in points; the wall stretches covers to fill its rows.
    pub cover_width: f32,
}

impl LibraryLook {
    pub const MIN_COVER: f32 = 92.;
    pub const MAX_COVER: f32 = 250.;

    pub fn next_layout(&mut self) {
        self.layout = match self.layout {
            Layout::Posters => Layout::Shelf,
            Layout::Shelf => Layout::Table,
            Layout::Table => Layout::Posters,
        };
    }

    pub fn resize(&mut self, by: f32) {
        self.cover_width = (self.cover_width + by).clamp(Self::MIN_COVER, Self::MAX_COVER);
    }
}

impl Default for LibraryLook {
    fn default() -> Self {
        Self { layout: Layout::default(), cover_width: 148. }
    }
}

impl Global for LibraryLook {}
