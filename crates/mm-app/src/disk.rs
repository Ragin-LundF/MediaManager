//! Changes to files in media folders: done at once, left out, or only noted for a preview. The code that makes them is
//! the same in all three cases.

use std::fs::File;
use std::hash::{DefaultHasher, Hasher as _};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mm_domain::ids::Timestamp;
use mm_domain::jobs::ErrorCode;
use mm_files::{Existing, FileError, LibraryRoot, TagPreview, TagWriteError};

use crate::app::{Core, now};
use crate::error::io_code;
use crate::events::Events;
use crate::scan::read_bytes;
use crate::{FileChangeKind, Services};

#[derive(Clone, Default)]
pub(crate) enum Disk {
    #[default]
    Write,
    /// Only the database changes.
    Keep,
    Rehearse(Arc<Mutex<Notes>>),
}

/// What a rehearsal would have done.
#[derive(Default)]
pub(crate) struct Notes {
    title: String,
    is_later: bool,
    is_damaged: bool,
    /// Folder of the library, old and new place.
    moves: Vec<(PathBuf, PathBuf, PathBuf)>,
    /// Folder of the library and the new folder.
    folders: Vec<(PathBuf, PathBuf)>,
    pub changes: Vec<Noted>,
}

pub(crate) struct Noted {
    pub title: String,
    pub root: PathBuf,
    pub path: PathBuf,
    pub kind: FileChangeKind,
    pub is_damaged: bool,
    pub is_later: bool,
    /// Different when the file was changed since, or gets another content.
    pub print: u64,
    /// Only for NFO files: the old and the new content.
    pub old: Option<Vec<u8>>,
    pub new: Option<Vec<u8>>,
}

pub(crate) fn is_nfo(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("nfo"))
}

impl Core {
    /// The same app, but no use case changes a file.
    pub fn without_files(&self) -> Self {
        let mut core = self.clone();
        core.disk = Disk::Keep;
        core
    }

    /// The same app on a copy of its database, for rehearsals that keep nobody waiting: media folders can be slow.
    pub fn copy(&self) -> mm_store::Result<Self> {
        let mut core = self.clone();
        core.store = Arc::new(self.store.copy()?);
        Ok(core)
    }

    /// Runs `work` as if it were real, and gives what it would have done to files. Nothing on the disk or in the
    /// database changes, and nobody hears of it. The caller holds [`Self::change_items`], or this is a [`Self::copy`].
    pub fn rehearse<T>(&self, work: impl FnOnce(&Self) -> T) -> mm_store::Result<(T, Vec<Noted>)> {
        let notes = Arc::new(Mutex::new(Notes::default()));
        let result = self.store.rehearse(|store| {
            let mut core = self.clone();
            core.store = store;
            core.disk = Disk::Rehearse(Arc::clone(&notes));
            core.events = Events::silent();
            core.suggestions = Arc::default();
            core.matches = Arc::default();
            work(&core)
        })?;
        Ok((result, std::mem::take(&mut lock(&notes).changes)))
    }

    pub fn changes_files(&self) -> bool {
        !matches!(self.disk, Disk::Keep)
    }

    pub fn is_rehearsal(&self) -> bool {
        matches!(self.disk, Disk::Rehearse(_))
    }

    fn notes(&self) -> Option<MutexGuard<'_, Notes>> {
        if let Disk::Rehearse(notes) = &self.disk { Some(lock(notes)) } else { None }
    }

    /// The title that the next changes are about.
    pub fn note_title(&self, title: &str) {
        if let Some(mut notes) = self.notes() {
            title.clone_into(&mut notes.title);
        }
    }

    /// Whether the next changes are made by a job that follows.
    pub fn note_later(&self, is_later: bool) {
        if let Some(mut notes) = self.notes() {
            notes.is_later = is_later;
        }
    }

    /// The old file cannot be read as a whole. It stays as it is, or the next change replaces it.
    pub fn note_damaged(&self, root: &LibraryRoot, path: &Path, stays: bool) {
        let Some(mut notes) = self.notes() else { return };
        notes.is_damaged = true;
        if stays {
            notes.add(root, path, FileChangeKind::Left, 0, None, None);
        }
    }

    /// `None` when there is no such file.
    pub fn read_file(&self, root: &LibraryRoot, path: &Path) -> Result<Option<Vec<u8>>, ErrorCode> {
        let place = if let Some(notes) = self.notes() {
            if let Some(content) = notes.content(root, path) {
                return Ok(Some(content));
            }
            notes.place(root, path)
        } else {
            root.resolve(path).map(Some)
        };
        let place = match place {
            Ok(Some(place)) => place,
            Ok(None) | Err(FileError::NotFound) => return Ok(None),
            Err(error) => return Err(error.code()),
        };
        match read_bytes(&place) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(io_code(&error)),
        }
    }

    /// Whether something is at this path, also a link to nowhere.
    pub fn has_file(&self, root: &LibraryRoot, path: &Path) -> bool {
        let Some(notes) = self.notes() else {
            return root.resolve(path).is_ok_and(|place| place.symlink_metadata().is_ok());
        };
        match notes.last_change(root, path) {
            Some(kind) => *kind != FileChangeKind::Trashed,
            None => notes.existing(root, path).is_ok_and(|file| file.is_some()),
        }
    }

    /// Fails when the folder does not exist.
    pub fn check_folder(&self, root: &LibraryRoot, folder: &Path) -> Result<(), FileError> {
        let file = folder.join("file");
        if let Some(notes) = self.notes() {
            notes.place(root, &file)?
        } else {
            Some(root.resolve(&file)?)
        };
        Ok(())
    }

    /// Changes the tags of an MP3 file as the preview shows. The only way from the app to the writer, so the setting is
    /// checked here too.
    pub fn write_tags(
        &self,
        root: &LibraryRoot,
        path: &Path,
        preview: &TagPreview,
        backup: &Path,
        cancel: &AtomicBool,
    ) -> Result<(), TagWriteError> {
        if !self.settings().is_ok_and(|settings| settings.write_mp3_tags) {
            return Err(kept(path).into());
        }
        self.change_audio(root, path, || root.write_tags(path, preview, backup, cancel))
    }

    /// Puts the old tags back.
    pub fn restore_tags(
        &self,
        root: &LibraryRoot,
        path: &Path,
        backup: &Path,
        cancel: &AtomicBool,
    ) -> Result<(), TagWriteError> {
        self.change_audio(root, path, || root.restore_tags(path, backup, cancel))
    }

    fn change_audio(
        &self,
        root: &LibraryRoot,
        path: &Path,
        change: impl FnOnce() -> Result<(), TagWriteError>,
    ) -> Result<(), TagWriteError> {
        if !matches!(self.disk, Disk::Write) {
            return Err(kept(path).into());
        }
        change()?;
        #[cfg(test)]
        crate::tags::tests::cut(root.path(), path)?;
        self.file_changed(root.path(), path);
        self.note_file(root.path(), path, FileChangeKind::Tags);
        Ok(())
    }

    /// Gives a song its name back after a write or restore that was cut off. `false` when a file is there.
    pub fn recover_tags(&self, root: &LibraryRoot, path: &Path, backup: &Path) -> Result<bool, TagWriteError> {
        if !matches!(self.disk, Disk::Write) {
            return Err(kept(path).into());
        }
        let is_back = root.recover_tags(path, backup)?;
        if is_back {
            self.file_changed(root.path(), path);
            self.note_file(root.path(), path, FileChangeKind::Tags);
        }
        Ok(is_back)
    }

    pub fn create_folders(&self, root: &LibraryRoot, folder: &Path) -> Result<(), FileError> {
        match &self.disk {
            Disk::Write => root.create_folders(folder),
            Disk::Keep => Err(kept(folder)),
            Disk::Rehearse(notes) => {
                lock(notes).folders.push((root.path().to_owned(), folder.to_owned()));
                Ok(())
            }
        }
    }

    /// Gives the size and the time of the file.
    pub fn write_file(&self, root: &LibraryRoot, path: &Path, content: &[u8]) -> Result<(u64, Timestamp), FileError> {
        self.write_with(root, path, content, |services| match services.write(root, path, content) {
            Err(FileError::NoTrash(_)) if self.may_delete() => {
                root.write(path, content, Existing::Replace).inspect(|()| self.note_deleted(root, path))
            }
            result => result,
        })
    }

    /// Like [`Self::write_file`], with a copy of `source`, which only has to exist when it is not a rehearsal.
    pub fn place_file(&self, root: &LibraryRoot, path: &Path, source: &Path) -> Result<(u64, Timestamp), FileError> {
        self.write_with(root, path, &[], |services| match services.place(root, path, source) {
            Err(FileError::NoTrash(_)) if self.may_delete() => {
                let mut source = File::open(source)?;
                root.write_from(path, &mut source, Existing::Replace).inspect(|()| self.note_deleted(root, path))
            }
            result => result,
        })
    }

    /// `content` is what a rehearsal notes.
    fn write_with(
        &self,
        root: &LibraryRoot,
        path: &Path,
        content: &[u8],
        write: impl FnOnce(&dyn Services) -> Result<(), FileError>,
    ) -> Result<(u64, Timestamp), FileError> {
        match &self.disk {
            Disk::Write => {
                let kind = if self.has_file(root, path) { FileChangeKind::Replaced } else { FileChangeKind::New };
                if let Err(error) = write(&*self.services) {
                    // The old file went first. On a drive that is gone, nobody knows.
                    let is_away = || self.check_folder(root, path.parent().unwrap_or(Path::new(""))).is_err();
                    if kind == FileChangeKind::Replaced && !self.has_file(root, path) && !is_away() {
                        self.file_changed(root.path(), path);
                        self.note_file(root.path(), path, FileChangeKind::Trashed);
                    }
                    return Err(error);
                }
                self.file_changed(root.path(), path);
                self.note_file(root.path(), path, kind);
                let metadata = root.resolve(path)?.metadata()?;
                Ok((metadata.len(), mm_scan::modified_of(&metadata)))
            }
            Disk::Keep => Err(kept(path)),
            Disk::Rehearse(notes) => {
                lock(notes).write(root, path, content)?;
                Ok((content.len() as u64, now()))
            }
        }
    }

    /// The old file, where another one took its place.
    fn note_deleted(&self, root: &LibraryRoot, path: &Path) {
        self.note_file(root.path(), path, FileChangeKind::Deleted);
    }

    /// Whether the user agreed to lose files where there is no trash.
    fn may_delete(&self) -> bool {
        self.settings().is_ok_and(|settings| settings.delete_without_trash)
    }

    pub fn move_to_trash(&self, root: &LibraryRoot, path: &Path) -> Result<(), FileError> {
        self.move_to_trash_or(root, path, || root.delete(path))
    }

    /// `delete` runs where there is no trash and the user agreed to lose files.
    pub fn move_to_trash_or(
        &self,
        root: &LibraryRoot,
        path: &Path,
        delete: impl FnOnce() -> Result<(), FileError>,
    ) -> Result<(), FileError> {
        match &self.disk {
            Disk::Write => {
                let (result, kind) = match self.services.move_to_trash(root, path) {
                    Err(FileError::NoTrash(_)) if self.may_delete() => (delete(), FileChangeKind::Deleted),
                    result => (result, FileChangeKind::Trashed),
                };
                if matches!(result, Ok(()) | Err(FileError::NotFound)) {
                    self.file_changed(root.path(), path);
                }
                if result.is_ok() {
                    self.note_file(root.path(), path, kind);
                }
                result
            }
            Disk::Keep => Err(kept(path)),
            Disk::Rehearse(notes) => {
                let mut notes = lock(notes);
                let stamp = notes.existing(root, path)?.ok_or(FileError::NotFound)?;
                notes.add(root, path, FileChangeKind::Trashed, stamp, None, None);
                Ok(())
            }
        }
    }

    /// Tidies up after files went to the trash. A folder with something in it stays, and so does one that cannot go.
    pub fn remove_empty_folder(&self, root: &LibraryRoot, folder: &Path) {
        if matches!(self.disk, Disk::Write)
            && let Err(error) = root.remove_empty_folder(folder)
        {
            tracing::debug!(%error, "folder kept");
        }
    }

    pub fn move_file(&self, root: &LibraryRoot, from: &Path, to: &Path) -> Result<(), FileError> {
        match &self.disk {
            Disk::Write => {
                root.rename(from, to)?;
                self.file_changed(root.path(), from);
                self.file_changed(root.path(), to);
                self.note_file(root.path(), to, FileChangeKind::Moved(from.to_owned()));
                Ok(())
            }
            Disk::Keep => Err(kept(from)),
            Disk::Rehearse(notes) => {
                let mut notes = lock(notes);
                let stamp = notes.existing(root, from)?.ok_or(FileError::NotFound)?;
                if notes.existing(root, to)?.is_some() && !notes.is_same_entry(root, from, to)? {
                    return Err(FileError::TargetExists);
                }
                notes.add(root, to, FileChangeKind::Moved(from.to_owned()), stamp, None, None);
                notes.moves.push((root.path().to_owned(), from.to_owned(), to.to_owned()));
                Ok(())
            }
        }
    }
}

/// Use cases ask [`Core::changes_files`] first; this is the net below them.
fn kept(path: &Path) -> FileError {
    tracing::error!(path = %path.display(), "a change to a file that nobody allowed");
    FileError::InvalidPath
}

fn lock(notes: &Mutex<Notes>) -> MutexGuard<'_, Notes> {
    notes.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Notes {
    fn content(&self, root: &LibraryRoot, path: &Path) -> Option<Vec<u8>> {
        self.changes.iter().find(|change| change.root == root.path() && change.path == path)?.new.clone()
    }

    fn last_change(&self, root: &LibraryRoot, path: &Path) -> Option<&FileChangeKind> {
        let mut changes = self.changes.iter().rev();
        changes.find(|change| change.root == root.path() && change.path == path).map(|change| &change.kind)
    }

    /// Where a file is really, before anything moved. `None` in a folder that is still to be created.
    fn place(&self, root: &LibraryRoot, path: &Path) -> Result<Option<PathBuf>, FileError> {
        let mut path = path.to_owned();
        for (_, from, to) in self.moves.iter().rev().filter(|(folder, ..)| folder == root.path()) {
            if let Ok(rest) = path.strip_prefix(to) {
                path = if rest.as_os_str().is_empty() { from.clone() } else { from.join(rest) };
            }
        }
        match root.resolve(&path) {
            Err(FileError::NotFound) => {
                let parent = path.parent().unwrap_or(Path::new(""));
                let is_new = |(folder, new): &(PathBuf, PathBuf)| folder == root.path() && new.starts_with(parent);
                if self.folders.iter().any(is_new) { Ok(None) } else { Err(FileError::NotFound) }
            }
            place => place.map(Some),
        }
    }

    /// Size and time of a file that exists. The time of a folder changes with every file in it, so it does not count.
    fn existing(&self, root: &LibraryRoot, path: &Path) -> Result<Option<u64>, FileError> {
        let Some(place) = self.place(root, path)? else { return Ok(None) };
        match place.symlink_metadata() {
            Ok(metadata) if metadata.is_dir() => Ok(Some(0)),
            Ok(metadata) => Ok(Some(hash(&(metadata.len(), metadata.modified().ok())))),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Whether only upper and lower case differ, on a volume that does not care.
    fn is_same_entry(&self, root: &LibraryRoot, from: &Path, to: &Path) -> Result<bool, FileError> {
        let Some((old, new)) = self.place(root, from)?.zip(self.place(root, to)?) else { return Ok(false) };
        Ok(mm_files::is_same_entry(from, to, &old.symlink_metadata()?, Some(&new.symlink_metadata()?)))
    }

    fn write(&mut self, root: &LibraryRoot, path: &Path, content: &[u8]) -> Result<(), FileError> {
        let new = is_nfo(path).then(|| content.to_vec());
        let known = self.changes.iter_mut().find(|change| change.root == root.path() && change.path == path);
        if let Some(known) = known.filter(|known| known.new.is_some()) {
            known.print = hash(&(known.print, content));
            known.new = new;
            return Ok(());
        }
        let is_gone = self.last_change(root, path) == Some(&FileChangeKind::Trashed);
        let Some(stamp) = self.existing(root, path)?.filter(|_| !is_gone) else {
            self.add(root, path, FileChangeKind::New, hash(&content), None, new);
            return Ok(());
        };
        let place = self.place(root, path)?.filter(|_| new.is_some());
        let old = place.map(|place| read_bytes(&place)).transpose()?;
        // Some volumes keep times only roughly, so the content of a text counts too.
        let print = hash(&(stamp, &old, content));
        self.add(root, path, FileChangeKind::Replaced, print, old, new);
        Ok(())
    }

    fn add(
        &mut self,
        root: &LibraryRoot,
        path: &Path,
        kind: FileChangeKind,
        print: u64,
        old: Option<Vec<u8>>,
        new: Option<Vec<u8>>,
    ) {
        self.changes.push(Noted {
            title: self.title.clone(),
            root: root.path().to_owned(),
            path: path.to_owned(),
            kind,
            is_damaged: std::mem::take(&mut self.is_damaged),
            is_later: self.is_later,
            print,
            old,
            new,
        });
    }
}

fn hash(value: &impl std::hash::Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}
