//! Reads the technical data of new videos.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mm_domain::ids::{JobId, LibraryId, MediaFileId};
use mm_domain::jobs::{ErrorCode, ItemError, JobKind};
use mm_probe::{Ffprobe, ProbeError};
use rayon::prelude::*;

use crate::App;
use crate::app::Core;
use crate::jobs::{JobContext, Stop};

/// More would only make a hard disk seek.
const THREADS: usize = 4;

impl App {
    /// Reads the technical data of the videos that have none. A scan starts this job by itself. It fails with
    /// [`ErrorCode::ToolMissing`] when there is no `ffprobe`.
    pub fn start_probe(&self, library: LibraryId) -> JobId {
        start(&self.core, library, false)
    }
}

pub(crate) fn start(core: &Arc<Core>, library: LibraryId, is_quiet: bool) -> JobId {
    let shared = Arc::clone(core);
    core.jobs.start_once(JobKind::Probe, library, is_quiet, move |job| run(&shared, library, job))
}

fn run(core: &Core, library: LibraryId, job: &JobContext) -> Result<(), Stop> {
    let videos = core.store.unprobed_videos(library)?;
    if videos.is_empty() {
        return Ok(());
    }
    let settings = core.store.settings()?;
    let ffprobe = Ffprobe::locate(settings.scan.ffprobe_path.as_deref())
        .map_err(|error| Stop::failed("ffprobe", error.code()))?;
    job.set_progress(0, u32::try_from(videos.len()).ok(), || name_of(&videos[0].1));
    let pool = rayon::ThreadPoolBuilder::new().num_threads(THREADS).build().map_err(|error| {
        tracing::error!(%error, "no threads for ffprobe");
        Stop::failed("", ErrorCode::Internal)
    })?;
    pool.install(|| {
        videos.par_iter().try_for_each(|(file, path)| {
            job.check()?;
            let label = name_of(path);
            if let Some(result) = job.guard(&label, || probe(core, &ffprobe, *file, path, job)) {
                result?;
            }
            job.items_changed(library);
            job.advance(|| label);
            Ok(())
        })
    })
}

fn probe(core: &Core, ffprobe: &Ffprobe, file: MediaFileId, path: &Path, job: &JobContext) -> Result<(), Stop> {
    let mut result = ffprobe.probe(path, job.cancel_flag());
    if matches!(&result, Err(error) if error.code() == ErrorCode::NotFound) {
        // Renamed since the job began?
        let moved: Option<PathBuf> = core.store.file_path(file)?.filter(|now| now != path);
        if let Some(path) = moved {
            result = ffprobe.probe(&path, job.cancel_flag());
        }
    }
    match result {
        Ok(info) => core.store.save_media_infos(&[(file, info)])?,
        Err(ProbeError::Cancelled) => return Err(Stop::Cancelled),
        Err(error) if error.code() == ErrorCode::ToolMissing => return Err(Stop::failed("ffprobe", error.code())),
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "cannot be probed");
            job.report(ItemError { item: None, label: name_of(path), code: error.code() });
        }
    }
    Ok(())
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}
