//! Writes NFO files. What is in a file already and unknown to the app stays in it.

mod movies;
mod music;
mod shows;

pub(crate) use movies::{media_info, save as save_movie};
pub(crate) use music::{save_music_album, save_music_artist};
pub(crate) use shows::block_of;

use std::path::Path;

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, JobId, LibraryId, RootId};
use mm_domain::jobs::{ErrorCode, JobKind};
use mm_files::LibraryRoot;
use mm_nfo::{NfoError, WriteOptions, is_unchanged};

use crate::app::Core;
use crate::items::{Scope, Target, write_file};
use crate::jobs::Stop;
use crate::preview::Outcome;
use crate::scan::offset_at;
use crate::series::Series;
use crate::{App, Files, ItemWork};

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
    pub fn writes(self, core: &Core, scope: &Scope) -> bool {
        match self {
            _ if !core.changes_files() => false,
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
    pub fn start_nfo_write(
        &self,
        library: LibraryId,
        items: Vec<ItemRef>,
        replace_damaged: bool,
        files: Files,
    ) -> JobId {
        self.start_work(JobKind::Nfo, library, items, ItemWork::Nfo { replace_damaged }, files)
    }
}

pub(crate) fn nfo_writer(
    core: &Core,
    library: LibraryId,
    replace_damaged: bool,
) -> Result<impl Fn(&Core, &Target) -> Outcome + use<>, Stop> {
    let scope = Scope::load(&core.store, library)?;
    let mode = NfoMode::Always { replace_damaged };
    Ok(move |core: &Core, target: &Target| {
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
            Target::Album(id) => match core.store.album(*id)?.filter(|album| album.library_id == library) {
                Some(album) => save_music_album(core, &scope, album, core.store.tracks(*id)?, mode)?,
                None => return Ok(None),
            },
            Target::Artist(id) => match core.store.artist(*id)?.filter(|artist| artist.library_id == library) {
                Some(artist) => save_music_artist(core, &scope, artist, mode)?,
                None => return Ok(None),
            },
        };
        Ok(Some((library, problems)))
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
        let old = self.core.read_file(self.root, &path)?;
        let is_safe = |bytes: &[u8]| bytes.trim_ascii().is_empty() || is_damaged(bytes).is_ok_and(|damaged| !damaged);
        let is_lossy = old.as_deref().is_some_and(|old| !is_safe(old));
        if is_lossy && !self.mode.replaces_damaged() {
            self.core.note_damaged(self.root, &path, true);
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
        if is_lossy {
            self.core.note_damaged(self.root, &path, false);
        }
        let root = (self.root, self.root_id);
        write_file(self.core, root, folder, name, FileRole::Nfo, content.as_bytes(), files).map_err(|error| {
            tracing::warn!(%error, path = %path.display(), "the NFO cannot be written");
            error.code()
        })
    }

    fn other_nfo(&self, path: &Path, files: &[MediaFile], is_safe: &impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        let others = files.iter().filter(|file| file.role == FileRole::Nfo && !file.missing && file.path != path);
        others.filter_map(|file| self.core.read_file(self.root, &file.path).ok()?).find(|bytes| is_safe(bytes))
    }
}
