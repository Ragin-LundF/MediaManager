//! Images for the screen.

use std::path::{Path, PathBuf};

use mm_domain::rows::ImageRef;
use mm_files::{ImageError, ThumbnailWidth, is_network};

use crate::offline::{image_in, is_own};
use crate::{App, Result};

impl App {
    /// A small copy of an image of the library, at most `width` wide, made when needed. `None` when the file is gone or
    /// no usable image.
    ///
    /// **Blocks** while it reads and scales, so call it on a worker thread.
    ///
    /// # Errors
    /// [`crate::Error::Database`].
    pub fn thumbnail(&self, image: ImageRef, width: ThumbnailWidth) -> Result<Option<PathBuf>> {
        let core = &self.core;
        if let Some(offline) = &core.offline {
            let path = image_in(offline.folder(), image);
            return Ok(path.and_then(|path| core.thumbnails.of_file(&path, 0, image.modified, width).ok()));
        }
        let Some(path) = core.store.file_path(image.file_id)? else {
            return Ok(None);
        };
        // On this computer it is far quicker to read than an original on a network drive.
        let copy = || self.offline_copy(image, true).ok().flatten().filter(|copy| is_wide_enough(copy, width));
        match core.thumbnails.of_file_or_copy(&path, image.modified, width, copy) {
            Ok(thumbnail) => Ok(Some(thumbnail)),
            Err(error) => {
                if !matches!(error, ImageError::Unreadable) {
                    tracing::debug!(%error, path = %path.display(), "no thumbnail");
                }
                // Its drive is away: better a small one than none.
                let copy = if matches!(error, ImageError::Io(_)) { self.offline_copy(image, false)? } else { None };
                Ok(copy.and_then(|copy| core.thumbnails.of_file(&copy, 0, image.modified, width).ok()))
            }
        }
    }

    /// The image in the offline library that this app keeps up to date.
    fn offline_copy(&self, image: ImageRef, only_local: bool) -> Result<Option<PathBuf>> {
        let folder = self.core.store.settings()?.offline.folder;
        let folder = folder.filter(|folder| !(only_local && is_network(folder)) && is_own(&self.core.folder, folder));
        Ok(folder.and_then(|folder| image_in(&folder, image)))
    }
}

/// Only backdrops are kept wider than 640 pixels there.
fn is_wide_enough(copy: &Path, width: ThumbnailWidth) -> bool {
    width != ThumbnailWidth::W1280 || ThumbnailWidth::W640.is_exceeded_by(copy)
}
