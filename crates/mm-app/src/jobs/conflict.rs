//! Which jobs must not run at the same time.

use mm_domain::ids::LibraryId;
use mm_domain::jobs::JobKind;

use super::JobStatus;

pub type Key = (JobKind, Option<LibraryId>);

pub fn key(status: &JobStatus) -> Key {
    (status.progress.kind, status.library)
}

/// A scan would take a file on its way for a missing one, and a rename leaves behind what is written meanwhile: they and
/// the trash have the files of a library for themselves. The others lock single items, so they can run side by side, but
/// two of the same kind would do the same work twice.
pub fn conflict((kind_a, library_a): Key, (kind_b, library_b): Key) -> bool {
    let share_library = library_a.is_none() || library_b.is_none() || library_a == library_b;
    share_library
        && (kind_a == kind_b
            || needs_all_files(kind_a) && uses_files(kind_b)
            || needs_all_files(kind_b) && uses_files(kind_a))
}

fn needs_all_files(kind: JobKind) -> bool {
    matches!(kind, JobKind::Scan | JobKind::Trash | JobKind::Rename | JobKind::UndoRename)
}

/// `ffprobe` only reads, and looks again when a file has moved.
fn uses_files(kind: JobKind) -> bool {
    kind != JobKind::Probe
}
