//! Images for the screen.

use std::path::PathBuf;

use mm_domain::rows::ImageRef;
use mm_files::{ImageError, ThumbnailWidth};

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
        // The size only tells versions of a file apart, and the time stamp does that already.
        match core.thumbnails.of_file(&path, 0, image.modified, width) {
            Ok(thumbnail) => Ok(Some(thumbnail)),
            Err(error) => {
                if !matches!(error, ImageError::Unreadable) {
                    tracing::debug!(%error, path = %path.display(), "no thumbnail");
                }
                if !matches!(error, ImageError::Io(_)) {
                    return Ok(None);
                }
                // Its drive is away, but the offline library may have it.
                let folder = core.store.settings()?.offline.folder;
                let folder = folder.filter(|folder| is_own(&core.folder, folder));
                let path = folder.and_then(|folder| image_in(&folder, image));
                Ok(path.and_then(|path| core.thumbnails.of_file(&path, 0, image.modified, width).ok()))
            }
        }
    }
}
