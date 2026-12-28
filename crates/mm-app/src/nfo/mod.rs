//! Writes NFO files. What is in a file already and unknown to the app stays in it.

mod movies;
mod shows;

pub(crate) use movies::{media_info, save as save_movie};

use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, JobId, LibraryId, RootId};
use mm_domain::jobs::{ErrorCode, JobKind};
use mm_files::{FileError, LibraryRoot};
use mm_nfo::{NfoError, WriteOptions, is_unchanged};

use crate::App;
use crate::app::Core;
use crate::error::io_code;
use crate::items::{Scope, Target, targets, write_file};
use crate::jobs::{JobContext, Stop};
use crate::scan::{offset_at, read_bytes};
use crate::series::Series;

/// Whether saving an item writes its NFO files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NfoMode {
    /// As the profile of the library says.
    Auto,
    /// The user asked for it.
    Always {
        /// Also when something in the old file cannot be read and gets lost.
        replace_damaged: bool,
    },
}

impl NfoMode {
    pub fn writes(self, scope: &Scope) -> bool {
        match self {
            Self::Auto => scope.profile().write_nfo && !scope.profile().servers.is_empty(),
            Self::Always { .. } => true,
        }
    }

    fn replaces_damaged(self) -> bool {
        self == Self::Always { replace_damaged: true }
    }
}

impl App {
    /// Writes the NFO files of items again, whatever the profile says; a show includes its seasons and episodes. A file
    /// that cannot be read as a whole is reported as [`ErrorCode::InvalidData`] and stays, unless `replace_damaged` is
    /// set. Files that would not change are left alone.
    pub fn start_nfo_write(&self, library: LibraryId, items: Vec<ItemRef>, replace_damaged: bool) -> JobId {
        let core = Arc::clone(&self.core);
        let mode = NfoMode::Always { replace_damaged };
        self.core.jobs.start(JobKind::Scrape, Some(library), move |job| run(&core, library, &items, mode, job))
    }
}

fn run(core: &Core, library: LibraryId, items: &[ItemRef], mode: NfoMode, job: &JobContext) -> Result<(), Stop> {
    let scope = Scope::load(&core.store, library)?;
    crate::bulk::each(core, &targets(&core.store, items)?, job, |target| {
        let problems = match target {
            Target::Movie(id) => match core.store.movie(*id)?.filter(|movie| movie.library_id == library) {
                Some(movie) => movies::save(core, &scope, movie, mode)?,
                None => return Ok(None),
            },
            Target::Set(id) => crate::sets::write_files(core, *id, mode)?,
            Target::Show(id, picked) => match Series::load(&core.store, *id)? {
                Some(series) if series.show.library_id == library => {
                    let picked = series.resolve(picked);
                    series.clone().save(core, &scope, Some(&series), mode, &picked)?
                }
                _ => return Ok(None),
            },
        };
        job.items_changed(library);
        Ok(Some(problems))
    })
}

/// Writes the files of one item into one folder.
pub(crate) struct Writer<'a> {
    pub core: &'a Core,
    pub scope: &'a Scope,
    pub root: &'a LibraryRoot,
    pub root_id: RootId,
    pub mode: NfoMode,
}

impl Writer<'_> {
    fn options(&self) -> WriteOptions {
        WriteOptions { servers: self.scope.profile().servers.clone(), artwork_urls: true, offset_at }
    }

    /// `is_damaged` reads an old file, `render` makes the new content from it.
    pub fn write(
        &self,
        folder: &Path,
        name: &str,
        files: &mut Vec<MediaFile>,
        is_damaged: impl Fn(&[u8]) -> Result<bool, NfoError>,
        render: impl Fn(Option<&[u8]>, &WriteOptions) -> Result<String, NfoError>,
    ) -> Result<(), ErrorCode> {
        let path = folder.join(name);
        let old = self.read(&path)?;
        let is_safe = |bytes: &[u8]| bytes.trim_ascii().is_empty() || is_damaged(bytes).is_ok_and(|damaged| !damaged);
        if !self.mode.replaces_damaged() && old.as_deref().is_some_and(|old| !is_safe(old)) {
            return Err(ErrorCode::InvalidData);
        }
        // A new name for the NFO must not lose what is in the file with the old name.
        let other = if old.is_some() { None } else { self.other_nfo(&path, files, &is_safe) };
        let options = self.options();
        let content = render(old.as_deref().or(other.as_deref()), &options)
            .or_else(|error| if self.mode.replaces_damaged() { render(None, &options) } else { Err(error) });
        let content = content.map_err(|error| {
            tracing::warn!(%error, path = %path.display(), "the NFO cannot be written");
            ErrorCode::InvalidData
        })?;
        if old.is_some_and(|old| is_unchanged(&old, &content)) {
            return Ok(());
        }
        let root = (self.root, self.root_id);
        write_file(self.core, root, folder, name, FileRole::Nfo, content.as_bytes(), files).map_err(|error| {
            tracing::warn!(%error, path = %path.display(), "the NFO cannot be written");
            error.code()
        })
    }

    fn other_nfo(&self, path: &Path, files: &[MediaFile], is_safe: &impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        let others = files.iter().filter(|file| file.role == FileRole::Nfo && !file.missing && file.path != path);
        others.filter_map(|file| self.read(&file.path).ok()?).find(|bytes| is_safe(bytes))
    }

    /// `None` when there is no such file.
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, ErrorCode> {
        let path = match self.root.resolve(path) {
            Ok(path) => path,
            Err(FileError::NotFound) => return Ok(None),
            Err(error) => return Err(error.code()),
        };
        match read_bytes(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(io_code(&error)),
        }
    }
}
