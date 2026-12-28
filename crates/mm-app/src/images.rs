//! Images for the screen.

use std::path::PathBuf;

use mm_domain::rows::ImageRef;
use mm_files::{ImageError, ThumbnailWidth};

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
        let Some(path) = self.core.store.file_path(image.file_id)? else {
            return Ok(None);
        };
        // The size only tells versions of a file apart, and the time stamp does that already.
        match self.core.thumbnails.of_file(&path, 0, image.modified, width) {
            Ok(thumbnail) => Ok(Some(thumbnail)),
            Err(error) => {
                if !matches!(error, ImageError::Unreadable) {
                    tracing::debug!(%error, path = %path.display(), "no thumbnail");
                }
                Ok(None)
            }
        }
    }
}
