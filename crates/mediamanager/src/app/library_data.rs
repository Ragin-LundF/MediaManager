//! All library data the views read, in one place: a GPUI global. Demo mode fills it now, `mm-app` later.
//!
//! Views only read ([`LibraryData::global`]) and redraw through `cx.observe_global::<LibraryData>`. Whoever owns the
//! data writes with [`LibraryData::update`]. Nothing here blocks: [`LoadImage`] is the one part that may, and the image
//! cache calls it on worker threads only.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{App, BorrowAppContext as _, Global};
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::jobs::JobProgress;
use mm_domain::library::Library;
use mm_domain::rows::ImageRef;

use super::title::{Gap, Title};

/// The content of an image, still encoded.
pub enum ImageBytes {
    /// JPEG, PNG or WebP.
    #[allow(dead_code, reason = "mm-app loads real images from B20 on")]
    Encoded(Vec<u8>),
    /// Only the generated art of demo mode.
    Svg(String),
}

/// Reads an image, at least as wide as the given number of pixels if the original is. May block.
pub type LoadImage = Arc<dyn Fn(ImageRef, u32) -> Option<ImageBytes> + Send + Sync>;

/// A running or finished job and the library it works on.
#[derive(Debug, Clone)]
pub struct Job {
    pub progress: JobProgress,
    pub library: Option<LibraryId>,
}

/// The titles of one library, in the order they were added, newest first.
pub struct Shelf {
    pub titles: Arc<[Title]>,
    gaps: HashMap<Gap, usize>,
}

impl Shelf {
    fn new(mut titles: Vec<Title>) -> Self {
        titles.sort_by_key(|title| std::cmp::Reverse(title.added()));
        let mut gaps = HashMap::new();
        for gap in [Gap::Episodes, Gap::Match, Gap::Poster, Gap::Nfo, Gap::Name, Gap::Backdrop] {
            gaps.insert(gap, titles.iter().filter(|title| title.has(gap)).count());
        }
        Self { titles: titles.into(), gaps }
    }

    pub fn gap_count(&self, gap: Gap) -> usize {
        self.gaps[&gap]
    }
}

pub struct LibraryData {
    libraries: Vec<Library>,
    shelves: HashMap<LibraryId, Shelf>,
    jobs: Vec<Job>,
    load_image: LoadImage,
}

impl Global for LibraryData {}

impl LibraryData {
    pub fn new(load_image: LoadImage) -> Self {
        Self { libraries: Vec::new(), shelves: HashMap::new(), jobs: Vec::new(), load_image }
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    #[allow(dead_code, reason = "mm-app fills the data from B20 on")]
    /// Changes the data; every view that observes it redraws.
    pub fn update(cx: &mut App, change: impl FnOnce(&mut Self)) {
        cx.update_global::<Self, _>(|data, _| change(data));
    }

    pub fn set_libraries(&mut self, libraries: Vec<Library>) {
        self.shelves.retain(|id, _| libraries.iter().any(|library| library.id == *id));
        self.libraries = libraries;
    }

    pub fn set_titles(&mut self, library: LibraryId, titles: Vec<Title>) {
        self.shelves.insert(library, Shelf::new(titles));
    }

    pub fn set_jobs(&mut self, jobs: Vec<Job>) {
        self.jobs = jobs;
    }

    pub fn libraries(&self) -> &[Library] {
        &self.libraries
    }

    pub fn library(&self, id: LibraryId) -> Option<&Library> {
        self.libraries.iter().find(|library| library.id == id)
    }

    /// `None` until the titles are loaded.
    pub fn shelf(&self, library: LibraryId) -> Option<&Shelf> {
        self.shelves.get(&library)
    }

    /// Unfinished jobs first, in the order they run.
    pub fn jobs(&self) -> &[Job] {
        &self.jobs
    }

    pub fn load_image(&self) -> LoadImage {
        Arc::clone(&self.load_image)
    }

    /// The library that holds `item`, and its title.
    pub fn find(&self, item: ItemRef) -> Option<(LibraryId, &Title)> {
        self.shelves.iter().find_map(|(library, shelf)| {
            shelf.titles.iter().find(|title| title.item() == item).map(|title| (*library, title))
        })
    }
}
