//! What a use case would do to the files in media folders, for the question before it does.

mod items;

use std::any::Any;
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mm_domain::ids::{ItemRef, Timestamp};

pub use items::ItemWork;
pub(crate) use items::Outcome;

use crate::app::{Core, now};
use crate::disk::{Noted, is_nfo};
use crate::{App, Error, Reply, Result};

/// What a use case may do to files in media folders.
#[derive(Debug, Clone)]
pub enum Files {
    /// All that is needed, without a preview.
    Write,
    /// Exactly what this preview shows. When an item or a file is different by now, nothing happens and the call fails
    /// with [`Error::FilesChanged`]; a job reports the item as `ErrorCode::Changed`.
    Shown(WritePreview),
    /// Nothing: only the library of the app changes.
    AppOnly,
    /// Nothing at all changes, not even the library. The preview lists what would happen to files.
    Preview(WritePreview),
}

impl Files {
    /// What the call that the preview was made for asked the internet; it is asked once, and used again for the
    /// writing.
    pub(crate) fn answer<T: Any + Send + Sync>(&self, ask: impl FnOnce() -> Result<T>) -> Result<Arc<T>> {
        let (Self::Preview(preview) | Self::Shown(preview)) = self else { return ask().map(Arc::new) };
        let known = lock(&preview.0.answer).clone();
        if let Some(known) = known.and_then(|known| known.downcast().ok()) {
            return Ok(known);
        }
        let answer = Arc::new(ask()?);
        *lock(&preview.0.answer) = Some(Arc::clone(&answer) as _);
        Ok(answer)
    }

    /// The time to be noted for a change: that of the preview, because it is in the files.
    pub(crate) fn now(&self) -> Timestamp {
        match self {
            Self::Preview(preview) | Self::Shown(preview) => preview.0.made,
            Self::Write | Self::AppOnly => now(),
        }
    }

    pub(crate) fn is_preview(&self) -> bool {
        matches!(self, Self::Preview(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FileChangeKind {
    New,
    /// The old file goes to the trash.
    Replaced,
    /// A file or folder gets another place; here is the old one.
    Moved(PathBuf),
    Trashed,
    /// Only the tags in an audio file are different.
    Tags,
    /// Gone for good, on a drive without a trash. No preview knows that before.
    Deleted,
    /// It would be replaced, but cannot be read as a whole. So it stays as it is.
    Left,
}

impl FileChangeKind {
    /// To be asked before the file is written.
    pub(crate) fn of_write(target: &Path) -> Self {
        if target.symlink_metadata().is_ok() { Self::Replaced } else { Self::New }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// Of the movie, set or show.
    pub title: String,
    /// Inside the folder of the library.
    pub path: PathBuf,
    pub kind: FileChangeKind,
    /// The old file cannot be read as a whole.
    pub is_damaged: bool,
    /// Made by the job that follows; the image is still to be downloaded.
    pub is_later: bool,
    /// Place of the old and the new text in the spool file.
    texts: Option<[Option<(u64, usize)>; 2]>,
}

impl FileChange {
    /// Whether [`WritePreview::texts`] has something to show.
    #[must_use]
    pub fn has_texts(&self) -> bool {
        self.texts.is_some()
    }
}

/// The files a use case would change, filled by a call with [`Files::Preview`]. Copies share their content.
#[derive(Clone)]
pub struct WritePreview(Arc<Shared>);

struct Shared {
    made: Timestamp,
    list: Mutex<List>,
    /// Texts of NFO files: thousands of them are too much for the memory.
    spool: Mutex<Option<File>>,
    answer: Arc<Mutex<Option<Arc<dyn Any + Send + Sync>>>>,
    is_cancelled: AtomicBool,
    done: AtomicUsize,
}

#[derive(Default)]
struct List {
    changes: Vec<FileChange>,
    /// Item, place and content of each change.
    prints: HashSet<Print>,
}

/// The item the user picked, folder of the library, path, kind and content.
type Print = (ItemRef, PathBuf, PathBuf, FileChangeKind, u64);

impl Default for WritePreview {
    fn default() -> Self {
        Self::with_answer(Arc::default())
    }
}

impl std::fmt::Debug for WritePreview {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("WritePreview").field("changes", &lock(&self.0.list).changes.len()).finish()
    }
}

impl WritePreview {
    fn with_answer(answer: Arc<Mutex<Option<Arc<dyn Any + Send + Sync>>>>) -> Self {
        Self(Arc::new(Shared {
            made: now(),
            list: Mutex::default(),
            spool: Mutex::default(),
            answer,
            is_cancelled: AtomicBool::new(false),
            done: AtomicUsize::new(0),
        }))
    }

    /// An empty one for the same call, after [`Error::FilesChanged`]. What was downloaded is not asked for again.
    #[must_use]
    pub fn again(&self) -> Self {
        Self::with_answer(Arc::clone(&self.0.answer))
    }

    /// Those of one title follow each other.
    #[must_use]
    pub fn changes(&self) -> Vec<FileChange> {
        lock(&self.0.list).changes.clone()
    }

    /// Whether no file would change.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        lock(&self.0.list).changes.iter().all(|change| change.kind == FileChangeKind::Left)
    }

    /// How many items [`App::preview_work`] is done with.
    #[must_use]
    pub fn done(&self) -> usize {
        self.0.done.load(Ordering::Relaxed)
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.0.is_cancelled.load(Ordering::Relaxed)
    }

    /// One more item is done.
    pub(crate) fn advance(&self) {
        self.0.done.fetch_add(1, Ordering::Relaxed);
    }

    /// Ends [`App::preview_work`] after the item in work.
    pub fn cancel(&self) {
        self.0.is_cancelled.store(true, Ordering::Relaxed);
    }

    /// The old and the new text of an NFO file; a new file has no old one.
    ///
    /// **Blocks**.
    ///
    /// # Errors
    /// The temporary file with the texts cannot be read.
    pub fn texts(&self, change: &FileChange) -> io::Result<(Option<String>, String)> {
        let mut spool = lock(&self.0.spool);
        let mut read = |place: Option<(u64, usize)>| {
            let Some(((start, length), spool)) = place.zip(spool.as_mut()) else { return Ok(None) };
            let mut bytes = vec![0; length];
            spool.seek(SeekFrom::Start(start))?;
            spool.read_exact(&mut bytes)?;
            io::Result::Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
        };
        let [old, new] = change.texts.unwrap_or_default();
        Ok((read(old)?, read(new)?.unwrap_or_default()))
    }

    /// Adds an invented change, for the demo mode.
    pub fn add_sample(&self, title: &str, path: &Path, kind: FileChangeKind, texts: Option<(Option<&str>, &str)>) {
        let (old, new) = texts.unzip();
        let noted = Noted {
            title: title.to_owned(),
            root: PathBuf::new(),
            path: path.to_owned(),
            kind,
            is_damaged: false,
            is_later: false,
            print: 0,
            old: old.flatten().map(|old| old.as_bytes().to_vec()),
            new: new.map(|new| new.as_bytes().to_vec()),
        };
        self.add(ItemRef::Movie(mm_domain::ids::MovieId::NEW), vec![noted]);
    }

    fn add(&self, item: ItemRef, changes: Vec<Noted>) {
        let prints = prints(item, &changes);
        let changes: Vec<FileChange> = changes.into_iter().map(|change| self.keep(change)).collect();
        let mut list = lock(&self.0.list);
        list.prints.extend(prints);
        list.changes.extend(changes);
    }

    /// Adds what `work` would do to files. `copy` is a [`Core::copy`].
    pub(crate) fn look<T, E: From<mm_store::Error>>(
        &self,
        copy: &Core,
        item: ItemRef,
        work: impl FnOnce(&Core) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let (result, changes) = copy.rehearse(work)?;
        self.add(item, changes);
        result
    }

    fn keep(&self, change: Noted) -> FileChange {
        let texts = is_nfo(&change.path).then_some(()).and(change.new).map(|new| {
            let texts = [change.old, Some(new)].map(|text| text.map(|text| self.spool(&text)).transpose());
            texts.map(|place| {
                place.unwrap_or_else(|error| {
                    tracing::warn!(%error, "no text for the preview");
                    None
                })
            })
        });
        let Noted { title, path, kind, is_damaged, is_later, .. } = change;
        FileChange { title, path, kind, is_damaged, is_later, texts }
    }

    fn spool(&self, text: &[u8]) -> io::Result<(u64, usize)> {
        let mut spool = lock(&self.0.spool);
        let file = match &mut *spool {
            Some(file) => file,
            None => spool.insert(tempfile::tempfile()?),
        };
        let start = file.seek(SeekFrom::End(0))?;
        file.write_all(text)?;
        Ok((start, text.len()))
    }

    /// Whether the preview has these changes of an item and no others.
    fn shows(&self, item: ItemRef, changes: &[Noted]) -> bool {
        let list = lock(&self.0.list);
        let shown: HashSet<&Print> = list.prints.iter().filter(|(owner, ..)| *owner == item).collect();
        let now = prints(item, changes);
        shown.len() == now.len() && now.iter().all(|print| shown.contains(print))
    }
}

fn prints(item: ItemRef, changes: &[Noted]) -> HashSet<Print> {
    let print = |change: &Noted| (item, change.root.clone(), change.path.clone(), change.kind.clone(), change.print);
    changes.iter().map(print).collect()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Changes an item as `files` says, while nobody else changes items. `work` runs twice for a shown preview: before
/// anything changes, a rehearsal tells whether everything is still as it was shown. `None` if it is not. A preview is
/// made on a copy, so nobody waits for it.
pub(crate) fn with_files<T, E: From<mm_store::Error>>(
    core: &Core,
    files: &Files,
    item: ItemRef,
    work: impl Fn(&Core) -> std::result::Result<T, E>,
) -> std::result::Result<Option<T>, E> {
    if let Files::Preview(preview) = files {
        return preview.look(&core.copy()?, item, work).map(Some);
    }
    let _changes = core.change_items();
    match files {
        Files::Write | Files::Preview(_) => {}
        Files::AppOnly => return work(&core.without_files()).map(Some),
        Files::Shown(preview) => {
            let (result, changes) = core.rehearse(&work)?;
            result?;
            if !preview.shows(item, &changes) {
                return Ok(None);
            }
        }
    }
    work(core).map(Some)
}

impl App {
    /// A change to one item, as `files` says.
    pub(crate) fn change<T: Send + 'static>(
        &self,
        files: Files,
        item: ItemRef,
        work: impl Fn(&Core) -> Result<T> + Send + 'static,
    ) -> Reply<T> {
        self.run(move |core| with_files(core, &files, item, work)?.ok_or(Error::FilesChanged))
    }
}
