use mm_domain::ids::LibraryId;
use mm_domain::library::LibraryKind;
use mm_domain::release::Resolution;
use rusqlite::params;

use crate::files::{AUDIO, VIDEO};
use crate::sql::Json;
use crate::{Result, Store};

/// Videos of one resolution in a library, or the tracks of a library with music.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredFiles {
    pub library: LibraryId,
    /// `None` for tracks, and for videos that `ffprobe` has not read.
    pub resolution: Option<Resolution>,
    pub files: usize,
    /// In bytes.
    pub size: u64,
}

impl Store {
    /// What the videos of each library take, and the tracks of those with music, as of the last scan. The highest
    /// resolution first, the unknown one last. Other files do not count, and neither do those that are gone.
    pub fn stored_files(&self) -> Result<Vec<StoredFiles>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached(
                "SELECT r.library_id, f.width, f.height, count(*) AS files, sum(f.size) AS size
                 FROM media_files f JOIN library_roots r ON r.id = f.root_id JOIN libraries l ON l.id = r.library_id
                 WHERE NOT f.missing AND f.role = iif(l.kind = ?1, ?2, ?3)
                 GROUP BY r.library_id, f.width, f.height",
            )?;
            let mut rows = statement.query(params![Json(LibraryKind::Music), AUDIO, VIDEO])?;
            let mut stored: Vec<StoredFiles> = Vec::new();
            while let Some(row) = rows.next()? {
                let library = LibraryId(row.get("library_id")?);
                let (width, height): (Option<u32>, Option<u32>) = (row.get("width")?, row.get("height")?);
                let resolution = width.zip(height).map(|(width, height)| Resolution::from_dimensions(width, height));
                let (files, size): (isize, i64) = (row.get("files")?, row.get("size")?);
                let (files, size) = (files.cast_unsigned(), size.cast_unsigned());
                match stored.iter_mut().find(|it| it.library == library && it.resolution == resolution) {
                    Some(same) => {
                        same.files += files;
                        same.size += size;
                    }
                    None => stored.push(StoredFiles { library, resolution, files, size }),
                }
            }
            stored.sort_by_key(|it| (it.library.0, std::cmp::Reverse(it.resolution)));
            Ok(stored)
        })
    }
}
