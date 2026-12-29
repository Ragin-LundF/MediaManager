//! Small copies of posters and other images on disk, ready for the wall.

mod index;
mod scale;

use std::collections::HashSet;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use mm_domain::ids::Timestamp;

use crate::images::{ImageError, read_image};
use index::{FileKind, Index, Key};

/// Widths in pixels. Smaller images keep their size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThumbnailWidth {
    W160,
    W320,
    W640,
    W1280,
}

impl ThumbnailWidth {
    /// Whether the image file is wider than this. Reads only its beginning.
    #[must_use]
    pub fn is_exceeded_by(self, path: &Path) -> bool {
        image::image_dimensions(path).is_ok_and(|(width, _)| width > self.pixels())
    }

    #[must_use]
    pub fn pixels(self) -> u32 {
        match self {
            Self::W160 => 160,
            Self::W320 => 320,
            Self::W640 => 640,
            Self::W1280 => 1280,
        }
    }
}

/// What a thumbnail is made from. A changed file is a new source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThumbnailSource<'a> {
    /// Size and time as the library knows them, so that a hit does not touch a sleeping network drive.
    File {
        path: &'a Path,
        size: u64,
        modified: Timestamp,
    },
    Url(&'a str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    Ready(PathBuf),
    /// The source was tried before and is no usable image.
    Unusable,
    Missing,
}

/// A folder with thumbnails that keeps its total size below a limit by dropping what was not used for the longest time.
#[derive(Debug)]
pub struct ThumbnailCache {
    folder: PathBuf,
    max_bytes: u64,
    state: Mutex<State>,
    finished: Condvar,
}

#[derive(Debug)]
struct State {
    index: Index,
    in_work: HashSet<Key>,
}

impl ThumbnailCache {
    /// The folder belongs to the cache alone and is created when needed.
    ///
    /// # Errors
    /// The folder cannot be created or read.
    pub fn open(folder: &Path, max_bytes: u64) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let state = State { index: Index::read(folder)?, in_work: HashSet::new() };
        let cache = Self { folder: folder.to_owned(), max_bytes, state: Mutex::new(state), finished: Condvar::new() };
        cache.clean_up(cache.lock());
        Ok(cache)
    }

    #[must_use]
    pub fn look_up(&self, source: &ThumbnailSource, width: ThumbnailWidth) -> Lookup {
        self.look_up_key(key_of(source, width), &mut self.lock())
    }

    /// The thumbnail of a file under a library root, made now when it is missing.
    ///
    /// # Errors
    /// The file cannot be read, or is no usable image; the second is remembered.
    pub fn of_file(
        &self,
        path: &Path,
        size: u64,
        modified: Timestamp,
        width: ThumbnailWidth,
    ) -> Result<PathBuf, ImageError> {
        self.get_or_create(&ThumbnailSource::File { path, size, modified }, width, || read_image(path))
    }

    /// As [`Self::of_file`], but made from the copy that `copy` finds, if that is a usable image.
    ///
    /// # Errors
    /// As [`Self::of_file`].
    pub fn of_file_or_copy(
        &self,
        path: &Path,
        modified: Timestamp,
        width: ThumbnailWidth,
        copy: impl FnOnce() -> Option<PathBuf>,
    ) -> Result<PathBuf, ImageError> {
        let scaled = |path: &Path| read_image(path).and_then(|content| scale::scale(&content, width.pixels()));
        self.get_or_make(key_of(&ThumbnailSource::File { path, size: 0, modified }, width), || {
            copy().and_then(|copy| scaled(&copy).ok()).map_or_else(|| scaled(path), Ok)
        })
    }

    /// Ending and content of a thumbnail for a place outside of the cache. A new one is not kept here, where it would push
    /// out what the screen needs. With `is_away` the file itself is not touched, as its drive could hang.
    ///
    /// # Errors
    /// As [`Self::of_file`].
    pub fn content_of(
        &self,
        path: &Path,
        modified: Timestamp,
        width: ThumbnailWidth,
        is_away: bool,
    ) -> Result<(&'static str, Vec<u8>), ImageError> {
        let key = key_of(&ThumbnailSource::File { path, size: 0, modified }, width);
        match self.look_up_key(key, &mut self.lock()) {
            Lookup::Unusable => return Err(ImageError::Unreadable),
            Lookup::Ready(ready) => {
                let is_png = ready.extension().is_some_and(|extension| extension == FileKind::Png.extension());
                let kind = if is_png { FileKind::Png } else { FileKind::Jpeg };
                if let Ok(content) = fs::read(&ready) {
                    return Ok((kind.extension(), content));
                }
            }
            Lookup::Missing => {}
        }
        if is_away {
            return Err(ImageError::Io(io::ErrorKind::NotFound.into()));
        }
        match read_image(path).and_then(|content| scale::scale(&content, width.pixels())) {
            Ok((kind, content)) => Ok((kind.extension(), content)),
            Err(error) => {
                if matches!(error, ImageError::Unreadable | ImageError::TooLarge) {
                    self.store(key, FileKind::Unusable, &[])?;
                }
                Err(error)
            }
        }
    }

    /// Requests for the same thumbnail wait for the first one instead of doing the work again. `load` gives the content
    /// of the source when it is needed.
    ///
    /// # Errors
    /// `load` fails, or the content is no usable image; the second is remembered.
    pub fn get_or_create(
        &self,
        source: &ThumbnailSource,
        width: ThumbnailWidth,
        load: impl FnOnce() -> Result<Vec<u8>, ImageError>,
    ) -> Result<PathBuf, ImageError> {
        self.get_or_make(key_of(source, width), || load().and_then(|content| scale::scale(&content, width.pixels())))
    }

    fn get_or_make(
        &self,
        key: Key,
        make: impl FnOnce() -> Result<(FileKind, Vec<u8>), ImageError>,
    ) -> Result<PathBuf, ImageError> {
        let mut state = self.lock();
        loop {
            match self.look_up_key(key, &mut state) {
                Lookup::Ready(path) => return Ok(path),
                Lookup::Unusable => return Err(ImageError::Unreadable),
                Lookup::Missing if state.in_work.insert(key) => break,
                Lookup::Missing => state = self.finished.wait(state).unwrap_or_else(PoisonError::into_inner),
            }
        }
        drop(state);
        let _work = Work { cache: self, key };
        let (kind, content) = match make() {
            Ok(thumbnail) => thumbnail,
            Err(error @ (ImageError::Unreadable | ImageError::TooLarge)) => {
                self.store(key, FileKind::Unusable, &[])?;
                return Err(error);
            }
            Err(error) => return Err(error),
        };
        Ok(self.store(key, kind, &content)?)
    }

    fn look_up_key(&self, key: Key, state: &mut State) -> Lookup {
        match state.index.use_entry(&self.folder, key) {
            None => Lookup::Missing,
            Some((FileKind::Unusable, _)) => Lookup::Unusable,
            Some((_, path)) => Lookup::Ready(path),
        }
    }

    fn store(&self, key: Key, kind: FileKind, content: &[u8]) -> io::Result<PathBuf> {
        let path = key.path(&self.folder, kind);
        let folder = path.parent().unwrap_or(&self.folder);
        fs::create_dir_all(folder)?;
        // Readers never see a half written file. No sync: a thumbnail can be made again.
        let mut file = tempfile::Builder::new().prefix(index::TEMP_PREFIX).tempfile_in(folder)?;
        file.write_all(content)?;
        file.persist(&path)?;
        let mut state = self.lock();
        state.index.add(key, kind, content.len() as u64);
        self.clean_up(state);
        Ok(path)
    }

    fn clean_up(&self, mut state: MutexGuard<State>) {
        let old = state.index.take_oldest(self.max_bytes);
        drop(state);
        for (key, kind) in old {
            if let Err(error) = fs::remove_file(key.path(&self.folder, kind)) {
                tracing::debug!(%error, "old thumbnail not removed");
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Lets the waiting requests go on, also when a decoder panics.
struct Work<'a> {
    cache: &'a ThumbnailCache,
    key: Key,
}

impl Drop for Work<'_> {
    fn drop(&mut self) {
        self.cache.lock().in_work.remove(&self.key);
        self.cache.finished.notify_all();
    }
}

fn key_of(source: &ThumbnailSource, width: ThumbnailWidth) -> Key {
    // A new Rust version may hash differently; then the thumbnails are made again and the old ones age out.
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    Key { source: hasher.finish(), width: width.pixels() }
}
