//! Which jobs must not run at the same time.

use mm_domain::ids::LibraryId;
use mm_domain::jobs::JobKind;

use super::JobStatus;

pub type Key = (JobKind, Option<LibraryId>);

pub fn key(status: &JobStatus) -> Key {
    (status.progress.kind, status.library)
}

/// A scan would take a file on its way for a missing one, and a rename leaves behind what is written meanwhile: they,
/// the trash and the writing of tags have the files of a library for themselves. The others lock single items, so they can
/// run side by side, but two of the same kind would do the same work twice.
pub fn conflict((kind_a, library_a): Key, (kind_b, library_b): Key) -> bool {
    share_library(library_a, library_b)
        && (kind_a == kind_b
            || needs_all_files(kind_a) && uses_files(kind_b)
            || needs_all_files(kind_b) && uses_files(kind_a))
}

/// Whether a job must not run while another one places a file in the library.
pub fn conflicts_with_placing((kind, library): Key, placing: LibraryId) -> bool {
    needs_all_files(kind) && share_library(library, Some(placing))
}

fn share_library(a: Option<LibraryId>, b: Option<LibraryId>) -> bool {
    a.is_none() || b.is_none() || a == b
}

fn needs_all_files(kind: JobKind) -> bool {
    matches!(
        kind,
        JobKind::Scan
            | JobKind::Trash
            | JobKind::Rename
            | JobKind::UndoRename
            | JobKind::WriteTags
            | JobKind::RestoreTags
    )
}

/// `ffprobe` and the check of videos only read, and look again when a file has moved. A sync and the matching of music change
/// only the database.
/// Trailers load for hours; they need the files only while one is placed, see `JobContext::place`. The offline library is
/// made from a copy of the database, and an image that is gone by then can wait.
pub fn uses_files(kind: JobKind) -> bool {
    !matches!(
        kind,
        JobKind::Probe
            | JobKind::Check
            | JobKind::MatchMusic
            | JobKind::Sync
            | JobKind::ServerRefresh
            | JobKind::Trailers
            | JobKind::Offline
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_written_while_nothing_else_touches_the_files() {
        const MUSIC: Option<LibraryId> = Some(LibraryId(1));
        const OTHER: Option<LibraryId> = Some(LibraryId(2));
        for tags in [JobKind::WriteTags, JobKind::RestoreTags] {
            for kind in [JobKind::Scan, JobKind::Trash, JobKind::Rename, JobKind::UndoRename, JobKind::Nfo] {
                assert!(conflict((tags, MUSIC), (kind, MUSIC)) && conflict((kind, MUSIC), (tags, MUSIC)), "{kind:?}");
                assert!(!conflict((tags, MUSIC), (kind, OTHER)), "{kind:?}");
                // A restore does not know its library before it runs.
                assert!(conflict((tags, None), (kind, OTHER)), "{kind:?}");
            }
            assert!(!conflict((tags, MUSIC), (JobKind::MatchMusic, MUSIC)));
        }
        assert!(conflict((JobKind::WriteTags, MUSIC), (JobKind::RestoreTags, None)));
    }
}
