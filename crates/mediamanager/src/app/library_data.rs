//! All library data the views read, in one place: a GPUI global. `app/backend` fills it, or demo mode.
//!
//! Views only read ([`LibraryData::global`]) and redraw through `cx.observe_global::<LibraryData>`. Whoever owns the
//! data writes with [`LibraryData::update`]. Nothing here blocks: [`LoadImage`] is the one part that may, and the image
//! cache calls it on worker threads only.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{App, BorrowAppContext as _, Global};
pub use mm_app::JobStatus as Job;
use mm_domain::ids::{ItemRef, JobId, LibraryId};
use mm_domain::library::Library;
use mm_domain::rows::ImageRef;

use super::criteria::{FacetValues, facets};
use super::title::{Gap, Title};

/// The content of an image, still encoded.
pub enum ImageBytes {
    /// JPEG, PNG or WebP.
    Encoded(Vec<u8>),
    /// Only the generated art of demo mode.
    Svg(String),
}

/// Reads an image, at least as wide as the given number of pixels if the original is. May block.
pub type LoadImage = Arc<dyn Fn(ImageRef, u32) -> Option<ImageBytes> + Send + Sync>;

/// The titles of one library, or the artists of one with music, in the order they were added, newest first.
pub struct Shelf {
    pub titles: Arc<[Title]>,
    /// What the titles can be filtered by.
    pub facets: Vec<FacetValues>,
    /// Videos and tracks that belong to no title, with their absolute paths.
    pub unassigned: Vec<PathBuf>,
    gaps: HashMap<Gap, usize>,
    /// Without the hidden ones and those that are gone.
    count: usize,
}

impl Shelf {
    /// Counts and sorts; build shelves with thousands of titles on a worker.
    pub fn new(mut titles: Vec<Title>) -> Self {
        titles.sort_by_key(|title| std::cmp::Reverse(title.added()));
        let mut gaps = HashMap::new();
        for gap in Gap::ALL {
            gaps.insert(gap, titles.iter().filter(|title| title.has(gap)).count());
        }
        let count = titles.iter().filter(|title| title.is_listed()).count();
        Self { facets: facets(&titles), titles: titles.into(), unassigned: Vec::new(), gaps, count }
    }

    pub fn with_unassigned(self, unassigned: Vec<PathBuf>) -> Self {
        Self { unassigned, ..self }
    }

    /// How many titles there are, without the hidden ones and those that are gone.
    pub fn count(&self) -> usize {
        self.count
    }

    pub fn gap_count(&self, gap: Gap) -> usize {
        self.gaps[&gap]
    }
}

/// Why a library cannot be used as usual.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// A folder cannot be reached: its titles are shown as last scanned, and nothing can be written.
    DriveMissing { folder: PathBuf, is_whole_library: bool },
    /// The titles could not be loaded.
    NotLoaded,
}

pub struct LibraryData {
    libraries: Vec<Library>,
    /// Also of libraries that are gone, whose jobs may still end.
    names: HashMap<LibraryId, String>,
    shelves: HashMap<LibraryId, Shelf>,
    /// Of the libraries with music, whose titles are the albums.
    artists: HashMap<LibraryId, Shelf>,
    troubles: HashMap<LibraryId, Trouble>,
    jobs: Vec<Job>,
    load_image: LoadImage,
}

impl Global for LibraryData {}

impl LibraryData {
    pub fn new(load_image: LoadImage) -> Self {
        Self {
            libraries: Vec::new(),
            names: HashMap::new(),
            shelves: HashMap::new(),
            artists: HashMap::new(),
            troubles: HashMap::new(),
            jobs: Vec::new(),
            load_image,
        }
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    /// Changes the data; every view that observes it redraws.
    pub fn update(cx: &mut App, change: impl FnOnce(&mut Self)) {
        cx.update_global::<Self, _>(|data, _| change(data));
    }

    pub fn set_libraries(&mut self, libraries: Vec<Library>) {
        for shelves in [&mut self.shelves, &mut self.artists] {
            shelves.retain(|id, _| libraries.iter().any(|library| library.id == *id));
        }
        self.names.extend(libraries.iter().map(|library| (library.id, library.name.clone())));
        self.libraries = libraries;
    }

    /// Empty for one that was never there.
    pub fn name_of(&self, library: LibraryId) -> &str {
        self.names.get(&library).map_or("", String::as_str)
    }

    pub fn set_shelf(&mut self, library: LibraryId, titles: Shelf) {
        self.shelves.insert(library, titles);
    }

    pub fn set_artists(&mut self, library: LibraryId, artists: Shelf) {
        self.artists.insert(library, artists);
    }

    pub fn set_trouble(&mut self, library: LibraryId, trouble: Option<Trouble>) {
        match trouble {
            Some(trouble) => self.troubles.insert(library, trouble),
            None => self.troubles.remove(&library),
        };
    }

    pub fn trouble(&self, library: LibraryId) -> Option<&Trouble> {
        self.troubles.get(&library)
    }

    pub fn set_jobs(&mut self, jobs: Vec<Job>) {
        self.jobs = jobs;
    }

    pub fn forget_jobs(&mut self, jobs: &[JobId]) {
        self.jobs.retain(|job| !jobs.contains(&job.progress.id));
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

    /// The titles of all libraries that are loaded. Compare them by address to see whether something has changed.
    pub fn all_titles(&self) -> Vec<Arc<[Title]>> {
        self.libraries.iter().filter_map(|library| Some(Arc::clone(&self.shelf(library.id)?.titles))).collect()
    }

    /// The artists of a library with music. `None` until they are loaded.
    pub fn artists(&self, library: LibraryId) -> Option<&Shelf> {
        self.artists.get(&library)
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
        let shelves = if matches!(item, ItemRef::Artist(_)) { &self.artists } else { &self.shelves };
        shelves.iter().find_map(|(library, shelf)| {
            shelf.titles.iter().find(|title| title.item() == item).map(|title| (*library, title))
        })
    }
}
