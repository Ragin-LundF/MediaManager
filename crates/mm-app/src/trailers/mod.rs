//! Trailers of movies and shows: the links that came with the metadata, loaded with `yt-dlp`.

mod links;
mod ytdlp;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ItemRef, JobId, LibraryId, RootId};
use mm_domain::jobs::{ErrorCode, JobKind};
use mm_domain::metadata::Trailer;
use mm_files::{FileError, LibraryRoot};
use mm_naming::names::{MoviePlace, movie_trailer, show_trailer};

use crate::app::Core;
use crate::items::{Scope, Target, label_of, place_file, problem, targets};
use crate::jobs::{JobContext, Stop};
use crate::preview::with_files;
use crate::retry::{self, Task};
use crate::{App, Error, Files, Reply, Result, WritePreview};
use links::watch_link;
use ytdlp::{Failure, YtDlp};

/// How many trailers are tried when one cannot be loaded.
const TRIES: usize = 3;

impl App {
    /// The trailers of a movie or show that can be loaded, the best one first: in the language of the library, then in
    /// others. They come with a match.
    pub fn trailers(&self, item: ItemRef) -> Reply<Vec<Trailer>> {
        self.run(move |core| Ok(Place::load(core, item)?.trailers))
    }

    /// What [`Self::start_trailer`] would do to files.
    pub fn preview_trailer(&self, item: ItemRef, preview: WritePreview) -> Reply<()> {
        self.change(Files::Preview(preview), item, move |core| Place::load(core, item)?.save(core, item, None))
    }

    /// Loads this trailer of a movie or show. The one it replaces goes to the trash.
    pub fn start_trailer(&self, library: LibraryId, item: ItemRef, trailer: Trailer, files: Files) -> JobId {
        let core = Arc::clone(&self.core);
        self.core.jobs.start(JobKind::Trailers, Some(library), move |job| {
            let core = core.for_job(job);
            let tool = tool(&core)?;
            let label = label_of(&core.store, item);
            job.set_progress(0, Some(1), || label.clone());
            job.guard(&label, || get(&core, &tool, library, (item, &label), &[trailer], Some(&files), job))
                .transpose()?;
            job.advance(|| label);
            Ok(())
        })
    }

    /// Loads the best trailer for the movies and shows that have none. A file that is there stays.
    pub fn start_trailers(&self, library: LibraryId, items: Vec<ItemRef>) -> JobId {
        start(&self.core, library, items, None)
    }
}

/// `failed`: only those of `items` that had problems.
pub(crate) fn start(core: &Arc<Core>, library: LibraryId, items: Vec<ItemRef>, failed: Option<Vec<ItemRef>>) -> JobId {
    let task = Task::Trailers(library, items.clone());
    let shared = Arc::clone(core);
    let id = core.jobs.start(JobKind::Trailers, Some(library), move |job| {
        let core = &*shared.for_job(job);
        let tool = tool(core)?;
        let targets = targets(&core.store, &retry::only(&core.store, items, failed)?)?;
        let total = u32::try_from(targets.len()).ok();
        job.set_progress(0, total, String::new);
        // A title can be gone when it is its turn.
        let labels: Vec<String> = targets.iter().map(|target| label_of(&core.store, target.item())).collect();
        for (target, label) in targets.iter().zip(labels) {
            job.check()?;
            job.guard(&label, || get_missing(core, &tool, library, (target, &label), job)).transpose()?;
            job.advance(|| label);
        }
        Ok(())
    });
    core.jobs.keep_task(id, task);
    id
}

/// After a match, if the user wants it: for the titles that lack a trailer and have a link.
pub(crate) fn start_found(core: &Arc<Core>, library: LibraryId, items: Vec<ItemRef>) -> mm_store::Result<()> {
    if core.store.settings()?.trailers.after_match {
        let is_wanted = |item: &ItemRef| {
            Place::load(core, *item).is_ok_and(|place| !place.has_trailer(core) && !place.trailers.is_empty())
        };
        let items: Vec<ItemRef> = items.into_iter().filter(is_wanted).collect();
        if !items.is_empty() {
            start(core, library, items, None);
        }
    }
    Ok(())
}

/// Notes in a rehearsal of a match what [`start_found`] will do.
pub(crate) fn rehearse(core: &Core, item: ItemRef) -> mm_store::Result<()> {
    if core.store.settings()?.trailers.after_match
        && let Ok(place) = Place::load(core, item)
        && !place.has_trailer(core)
        && !place.trailers.is_empty()
        && let Err(error) = place.save(core, item, None)
    {
        tracing::debug!(%error, "no preview of a trailer");
    }
    Ok(())
}

fn tool(core: &Core) -> std::result::Result<YtDlp, Stop> {
    YtDlp::locate(&core.settings()?.trailers).ok_or_else(|| Stop::failed("yt-dlp", ErrorCode::YtDlpMissing))
}

fn get_missing(
    core: &Core,
    tool: &YtDlp,
    library: LibraryId,
    (target, label): (&Target, &str),
    job: &JobContext,
) -> std::result::Result<(), Stop> {
    let item = target.item();
    match (target, Place::load(core, item)) {
        // Parts of a show have no trailer of their own.
        (Target::Show(_, picked), _) if !picked.show => Ok(()),
        (Target::Set(_), _) => Ok(()),
        (_, Ok(place)) if place.has_trailer(core) => Ok(()),
        (_, Ok(place)) => {
            // Whether it can be placed at all turns out before the download.
            let rehearsal = with_files(core, &Files::Preview(WritePreview::default()), item, |core| {
                Place::load(core, item)?.save(core, item, None)
            });
            match rehearsal {
                Ok(_) => get(core, tool, library, (item, label), &place.trailers, None, job),
                Err(error) => {
                    job.report(problem(item, label, code_of(&error)));
                    Ok(())
                }
            }
        }
        (_, Err(error)) => {
            job.report(problem(item, label, code_of(&error)));
            Ok(())
        }
    }
}

/// Loads the first of `trailers` that works. Without `files`, it only goes where still none is: a scan or a rename may
/// have come between, so the place is looked up when the video is there.
fn get(
    core: &Core,
    tool: &YtDlp,
    library: LibraryId,
    (item, label): (ItemRef, &str),
    trailers: &[Trailer],
    files: Option<&Files>,
    job: &JobContext,
) -> std::result::Result<(), Stop> {
    let links: Vec<String> = trailers.iter().filter_map(|trailer| watch_link(&trailer.url)).take(TRIES).collect();
    let mut reason = ErrorCode::NoTrailer;
    for link in links {
        let folder = tempfile::tempdir().map_err(|error| {
            tracing::error!(%error, "no temporary folder");
            Stop::failed("", ErrorCode::Internal)
        })?;
        let show = |percent| job.set_current(|| format!("{label} · {percent} %"));
        let video = match tool.load(&link, folder.path(), job.cancel_flag(), show) {
            Ok(video) => video,
            Err(Failure::Cancelled) => return Err(Stop::Cancelled),
            Err(Failure::Failed) => {
                reason = ErrorCode::TrailerFailed;
                continue;
            }
        };
        // shortcut: nobody else can change titles while the file is copied; copy outside of the lock when slow network
        // drives make that a problem
        let place = || {
            with_files(core, files.unwrap_or(&Files::Write), item, |core| {
                let place = Place::load(core, item)?;
                if files.is_none() && place.has_trailer(core) {
                    return Err(Error::File(ErrorCode::Changed));
                }
                place.save(core, item, Some(&video)).map(|()| place.library)
            })
        };
        let saved = job.place(library, place)?;
        reason = match saved {
            Ok(Some(library)) => {
                job.items_changed(library);
                return Ok(());
            }
            Ok(None) => ErrorCode::Changed,
            Err(error) => code_of(&error),
        };
        break;
    }
    job.report(problem(item, label, reason));
    Ok(())
}

fn code_of(error: &Error) -> ErrorCode {
    match error {
        Error::File(code) => *code,
        Error::NotFound => ErrorCode::NotFound,
        _ => ErrorCode::Internal,
    }
}

/// Where the trailer of a movie or show belongs, and what is there.
struct Place {
    title: String,
    library: LibraryId,
    root: LibraryRoot,
    root_id: RootId,
    folder: PathBuf,
    name: String,
    files: Vec<MediaFile>,
    trailers: Vec<Trailer>,
}

impl Place {
    fn load(core: &Core, item: ItemRef) -> Result<Self> {
        let (store, extension) = (&core.store, "mp4");
        let (title, library, root_id, folder, name, files, trailers) = match item {
            ItemRef::Movie(id) => {
                let movie = store.movie(id)?.ok_or(Error::NotFound)?;
                let name = movie_trailer(&MoviePlace::of(&movie), extension).ok_or(Error::NotFound)?;
                let metadata = movie.metadata;
                (metadata.title, movie.library_id, movie.root_id, movie.folder, name, movie.files, metadata.trailers)
            }
            ItemRef::Show(id) => {
                let show = store.show(id)?.ok_or(Error::NotFound)?;
                let (name, metadata) = (show_trailer(extension), show.metadata);
                (metadata.title, show.library_id, show.root_id, show.folder, name, show.files, metadata.trailers)
            }
            ItemRef::MovieSet(_) | ItemRef::Season(_) | ItemRef::Episode(_) => return Err(Error::NotFound),
        };
        let root = Scope::load(store, library)?.open_root(root_id)?;
        let trailers = trailers.into_iter().filter(|trailer| watch_link(&trailer.url).is_some()).collect();
        Ok(Self { title, library, root, root_id, folder, name, files, trailers })
    }

    /// Also one the library does not know yet.
    fn has_trailer(&self, core: &Core) -> bool {
        self.files.iter().any(|file| file.role == FileRole::Trailer && !file.missing)
            || core.has_file(&self.root, &self.folder.join(&self.name))
    }

    /// `video` is only missing in a rehearsal. Trailers with the same name and another ending go to the trash.
    fn save(&self, core: &Core, item: ItemRef, video: Option<&Path>) -> Result<()> {
        core.note_title(&self.title);
        let mut files = self.files.clone();
        let path = self.folder.join(&self.name);
        core.note_later(true);
        let source = video.unwrap_or(Path::new(""));
        let placed = place_file(core, (&self.root, self.root_id), &path, FileRole::Trailer, source, &mut files);
        core.note_later(false);
        placed?;
        let is_replaced = |file: &&MediaFile| {
            file.role == FileRole::Trailer && !file.missing && file.path != path && {
                file.path.with_extension("") == path.with_extension("")
            }
        };
        let old: Vec<PathBuf> = files.iter().filter(is_replaced).map(|file| file.path.clone()).collect();
        let mut result = Ok(());
        for path in old {
            match core.move_to_trash(&self.root, &path) {
                Ok(()) | Err(FileError::NotFound) => files.retain(|file| file.path != path),
                Err(error) => result = Err(error.into()),
            }
        }
        keep(core, item, files)?;
        result
    }
}

fn keep(core: &Core, item: ItemRef, files: Vec<MediaFile>) -> Result<()> {
    match item {
        ItemRef::Movie(id) => {
            let mut movie = core.store.movie(id)?.ok_or(Error::NotFound)?;
            movie.files = files;
            core.store.save_movies(&[movie])?;
        }
        ItemRef::Show(id) => {
            let mut show = core.store.show(id)?.ok_or(Error::NotFound)?;
            show.files = files;
            core.store.save_shows(&[show])?;
        }
        _ => return Err(Error::NotFound),
    }
    Ok(())
}
