//! Brings the offline library up to date: first what is missing, then the database in one step, then what is left over.
//! So whatever cuts it off, the database that is there finds its images.

use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::JobId;
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_domain::rows::ImageRef;
use mm_files::{Existing, FileError, ImageError, LibraryRoot, ThumbnailWidth};
use mm_store::{ShownImage, Store};
use rayon::prelude::*;

use super::folder::{self, OfflineFolder, OfflineState, has_library, own_images};
use super::{About, LIBRARY, id, image_name, is_own, reduced};
use crate::app::{Core, now};
use crate::backup::{DATABASE, looks_of, place_for_copy};
use crate::error::io_code;
use crate::jobs::{JobContext, Stop};
use crate::{App, Error, FileChangeKind, Reply, Result};

/// More would only make a hard disk seek.
const THREADS: usize = 4;

impl App {
    /// Whether an offline library can be kept in this folder, and what is there already.
    ///
    /// Fails with [`Error::RootOverlaps`], [`Error::FolderNotEmpty`] or [`Error::File`].
    pub fn check_offline_folder(&self, folder: PathBuf) -> Reply<OfflineFolder> {
        self.run(move |core| folder::look_into(core, &folder::open(core, &folder)?.0))
    }

    /// Writes a first offline library in place of one that is there. Images stay if they are from this app. Gives the real
    /// folder for the settings. Fails like [`Self::check_offline_folder`].
    pub fn accept_offline_folder(&self, folder: PathBuf) -> Reply<PathBuf> {
        self.run(move |core| {
            if core.offline.is_some() {
                return Err(Error::ReadOnly);
            }
            let (root, _) = folder::open(core, &folder)?;
            let is_own = folder::look_into(core, &root)? == OfflineFolder::Own;
            let copy = Copy::of(core)?;
            let id = id::own_or_new(&core.folder).map_err(Error::DataFolder)?;
            if is_own {
                id::write(&root, &id, "")?;
            } else {
                id::clear(&root).map_err(|error| Error::File(io_code(&error)))?;
            }
            let kind = FileChangeKind::of_write(&root.path().join(LIBRARY));
            copy.hand_over(&root)?;
            core.note_file(root.path(), Path::new(LIBRARY), kind);
            if !is_own {
                // The same numbers mean other files there. The id comes last: until then nobody takes the images for ours.
                let images = own_images(&root).and_then(folder::remove);
                images.map_err(|error| Error::File(io_code(&error)))?;
                id::write(&root, &id, "")?;
            }
            Ok(root.path().to_owned())
        })
    }

    /// Brings the offline library in the folder of the settings up to date, as a job. The user asked for it.
    pub fn update_offline_library(&self, folder: PathBuf) -> JobId {
        start(&self.core, folder, false)
    }

    /// Whether the offline library is there and when it was written.
    pub fn offline_library_state(&self, folder: PathBuf) -> Reply<OfflineState> {
        self.run(move |core| {
            Ok(match folder.join(LIBRARY).metadata() {
                Ok(file) if file.is_file() && is_own(&core.folder, &folder) => {
                    OfflineState::Written(mm_scan::modified_of(&file))
                }
                Ok(file) if file.is_file() => OfflineState::Foreign,
                _ => OfflineState::Away,
            })
        })
    }
}

pub(super) fn start(core: &Arc<Core>, folder: PathBuf, is_quiet: bool) -> JobId {
    let shared = Arc::clone(core);
    core.jobs.start_once(JobKind::Offline, None, is_quiet, move |job| {
        let result = run(&shared, &folder, job);
        match &result {
            Ok(()) => shared.offline_failed.store(false, Ordering::Relaxed),
            // It tries again after every change, but once is enough to know that the drive is full.
            Err(Stop::Failed(_)) if !shared.offline_failed.swap(true, Ordering::Relaxed) => job.say_aloud(),
            Err(_) => {}
        }
        result
    })
}

fn run(core: &Core, folder: &Path, job: &JobContext) -> std::result::Result<(), Stop> {
    let failed = |error: Error| {
        tracing::warn!(%error, "the offline library cannot be brought up to date");
        Stop::from_error(&folder.display().to_string(), &error)
    };
    let refused = |error: FileError| failed(Error::File(error.code()));
    let check_there = || check_there(core, folder);
    if let Err(error) = check_there() {
        return if job.is_quiet() { Ok(()) } else { Err(refused(error)) };
    }
    let (root, away) = folder::open(core, folder).map_err(failed)?;
    folder::remove_unfinished(&root).map_err(|error| refused(error.into()))?;
    // Before the copy: what changes in between is copied once more.
    let state = state_of(core).map_err(failed)?;
    let copy = Copy::of(core).map_err(failed)?;
    job.check()?;

    let there = own_images(&root).map_err(|error| refused(error.into()))?;
    let usable: HashSet<ImageRef> = there.iter().filter(|own| !own.is_empty).map(|own| own.image).collect();
    let missing: Vec<&ShownImage> = copy.images.iter().filter(|shown| !usable.contains(&shown.image)).collect();
    let unread: Mutex<BTreeSet<&Path>> = Mutex::default();
    // Also of a drive that went away meanwhile. Then the copy is not complete.
    let has_unread = AtomicBool::new(false);
    job.set_progress(0, u32::try_from(missing.len()).ok(), String::new);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(THREADS).build().map_err(|error| {
        tracing::error!(%error, "no threads for images");
        Stop::failed("", ErrorCode::Internal)
    })?;
    pool.install(|| {
        missing.par_iter().try_for_each(|shown| -> std::result::Result<(), Stop> {
            job.check()?;
            let label = shown.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let is_away = away.contains(&shown.root);
            let image = job.guard(&label, || image_of(core, shown, is_away));
            if matches!(image, Some(Err(ImageError::Io(_)))) {
                has_unread.store(true, Ordering::Relaxed);
            }
            match image {
                Some(Ok((ending, content))) => {
                    check_there().and_then(|()| add(&root, shown.image, ending, &content)).map_err(refused)?;
                }
                Some(Err(ImageError::Io(_))) if is_away => {
                    unread.lock().unwrap_or_else(PoisonError::into_inner).insert(&shown.root);
                }
                Some(Err(error)) if !job.is_quiet() => {
                    job.report(ItemError { item: None, label: shown.path.display().to_string(), code: error.code() });
                }
                Some(Err(_)) | None => {}
            }
            job.advance(|| label);
            Ok(())
        })
    })?;
    let unread = unread.into_inner().unwrap_or_else(PoisonError::into_inner);
    if !job.is_quiet() {
        for root in &unread {
            job.report(ItemError { item: None, label: root.display().to_string(), code: ErrorCode::NotFound });
        }
    }
    job.check()?;
    let id = id::own_or_new(&core.folder).map_err(|error| failed(Error::DataFolder(error)))?;
    check_there().and_then(|()| id::write(&root, &id, "")).map_err(refused)?;
    copy.hand_over(&root).map_err(failed)?;
    // The images are only a cache.
    core.for_job(job).note_file(root.path(), Path::new(LIBRARY), FileChangeKind::Replaced);
    let wanted: HashSet<ImageRef> = copy.images.iter().map(|shown| shown.image).collect();
    check_there().map_err(refused)?;
    // One that stays is tried again next time.
    let _ = folder::remove(there.into_iter().filter(|own| !wanted.contains(&own.image)));
    if !has_unread.into_inner() {
        check_there().and_then(|()| id::write(&root, &id, &state)).map_err(refused)?;
    }
    Ok(())
}

/// Changes with everything the user would see in the offline library, apart from saved views and the like.
pub(super) fn state_of(core: &Core) -> Result<String> {
    let settings = serde_json::to_string(&reduced(&core.store.settings()?)).map_err(|_| Error::Internal)?;
    let mut hasher = DefaultHasher::new();
    (core.store.fingerprint()?, settings).hash(&mut hasher);
    Ok(format!("{:016x}", hasher.finish()))
}

fn image_of(
    core: &Core,
    shown: &ShownImage,
    is_away: bool,
) -> std::result::Result<(&'static str, Vec<u8>), ImageError> {
    let width = if shown.kind == ArtworkKind::Fanart { ThumbnailWidth::W1280 } else { ThumbnailWidth::W640 };
    core.thumbnails.content_of(&shown.path, shown.image.modified, width, is_away)
}

fn add(root: &LibraryRoot, image: ImageRef, ending: &str, content: &[u8]) -> std::result::Result<(), FileError> {
    let Some(path) = image_name(image, ending) else { return Ok(()) };
    root.create_folders(path.parent().unwrap_or(Path::new("")))?;
    root.write(&path, content, Existing::Replace)
}

/// Without the library, the drive is gone and this is the place where it belongs. With another one, it is another drive.
fn check_there(core: &Core, folder: &Path) -> std::result::Result<(), FileError> {
    if has_library(folder) && is_own(&core.folder, folder) { Ok(()) } else { Err(FileError::NotFound) }
}

/// The database of one moment, ready to be handed over.
struct Copy {
    folder: tempfile::TempDir,
    /// Those the database knows.
    images: Vec<ShownImage>,
}

impl Copy {
    fn of(core: &Core) -> Result<Self> {
        // Gone at the end of this function.
        let whole = place_for_copy(&core.folder)?;
        let folder = place_for_copy(&core.folder)?;
        let whole = whole.path().join(DATABASE);
        core.store.back_up(&whole, None)?;
        let store = Store::open(&whole)?;
        store.clear_rename_history()?;
        store.save_settings(&reduced(&store.settings()?))?;
        let about = About { written: now().0, looks: looks_of(&core.folder) };
        let about = serde_json::to_string(&about).map_err(|_| Error::Internal)?;
        // Once more, because the settings from before can still be in unused parts of the file.
        store.back_up(&folder.path().join(DATABASE), Some(&about))?;
        Ok(Self { images: store.shown_images()?, folder })
    }

    fn hand_over(&self, root: &LibraryRoot) -> Result<()> {
        let mut content = File::open(self.folder.path().join(DATABASE)).map_err(Error::DataFolder)?;
        Ok(root.write_from(Path::new(LIBRARY), &mut content, Existing::Replace)?)
    }
}
