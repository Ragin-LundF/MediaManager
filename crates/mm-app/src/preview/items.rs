use mm_domain::ids::{ItemRef, LibraryId, MediaFileId};
use mm_domain::jobs::{ErrorCode, ItemError};

use super::{Files, WritePreview};
use crate::app::Core;
use crate::bulk::{BulkChange, changer, trasher, version_trasher};
use crate::items::{Target, targets};
use crate::jobs::Stop;
use crate::nfo::nfo_writer;
use crate::{App, Error, Reply};

/// Work on many items that changes files.
#[derive(Debug, Clone, PartialEq)]
pub enum ItemWork {
    /// [`App::start_nfo_write`]
    Nfo { replace_damaged: bool },
    /// [`App::start_change`]
    Change(Vec<BulkChange>),
    /// [`App::start_trash`]
    Trash,
    /// [`App::start_version_trash`], for the version that this video belongs to.
    TrashVersion(MediaFileId),
}

/// What happens to one item: its library and what went wrong with its files, or `None` when it is gone.
pub(crate) type Outcome = Result<Option<(LibraryId, Vec<ItemError>)>, Stop>;

pub(crate) type Work = Box<dyn Fn(&Core, &Target) -> Outcome + Send>;

impl ItemWork {
    pub(crate) fn prepare(self, core: &Core, library: LibraryId, files: &Files) -> Result<Work, Stop> {
        Ok(match self {
            Self::Nfo { replace_damaged } => Box::new(nfo_writer(core, library, replace_damaged)?),
            Self::Change(changes) => Box::new(changer(core, library, changes, files.now())?),
            Self::Trash => Box::new(trasher(core, library)?),
            Self::TrashVersion(video) => Box::new(version_trasher(core, library, video)?),
        })
    }
}

impl App {
    /// Fills `preview` with what a job would do to files, item by item. It can be cancelled, also by the end of the
    /// app, and is not complete then.
    pub fn preview_work(
        &self,
        library: LibraryId,
        items: Vec<ItemRef>,
        work: ItemWork,
        preview: WritePreview,
    ) -> Reply<()> {
        // It goes or it stays: a question without files would hide why.
        let is_refusal = matches!(work, ItemWork::TrashVersion(_));
        self.run(move |core| {
            let copy = core.copy()?;
            let result = work.prepare(&copy, library, &Files::Preview(preview.clone())).and_then(|work| {
                for target in targets(&copy.store, &items)? {
                    if preview.is_cancelled() || core.jobs.is_closed() {
                        return Err(Stop::Cancelled);
                    }
                    let outcome = preview.look(&copy, target.item(), |core| work(core, &target))?;
                    if is_refusal {
                        let problem =
                            outcome.map_or(Some(ErrorCode::NotFound), |(_, problems)| Some(problems.first()?.code));
                        problem.map_or(Ok(()), |code| Err(Stop::failed("", code)))?;
                    }
                    preview.advance();
                }
                Ok(())
            });
            result.map_err(|stop| match stop {
                Stop::Cancelled => Error::Internal,
                Stop::Failed(error) => Error::File(error.code),
            })
        })
    }
}
