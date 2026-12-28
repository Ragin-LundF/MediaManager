//! Pictures that belong to no library: candidates of a provider, or a file the user is about to choose. They get an
//! [`ImageRef`] of their own, so `ui/images` loads, keeps and colours them like every poster.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use mm_domain::ids::{MediaFileId, Timestamp};
use mm_domain::rows::ImageRef;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    Url(String),
    File(PathBuf),
}

#[derive(Default)]
struct Known {
    /// The first one has the id -1; files of a library have positive ids.
    sources: Vec<Source>,
    ids: HashMap<Source, i64>,
}

static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);
static ATTEMPT: AtomicI64 = AtomicI64::new(0);

fn known() -> MutexGuard<'static, Known> {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The same source gives the same picture.
pub fn picture(source: Source) -> ImageRef {
    let mut known = known();
    let next = -i64::try_from(known.sources.len()).unwrap_or(i64::MAX - 1) - 1;
    let id = *known.ids.entry(source.clone()).or_insert(next);
    if id == next {
        known.sources.push(source);
    }
    ImageRef { file_id: MediaFileId(id), modified: Timestamp(ATTEMPT.load(Ordering::Relaxed)) }
}

/// Pictures that could not be loaded are not tried again before this.
pub fn try_again() {
    ATTEMPT.fetch_add(1, Ordering::Relaxed);
}

/// `None` for a picture of the library.
pub fn source_of(image: ImageRef) -> Option<Source> {
    let place = usize::try_from(-image.file_id.0).ok()?.checked_sub(1)?;
    known().sources.get(place).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_leads_back_to_its_source() {
        let (one, two) = (Source::Url("https://a.test/1".into()), Source::File("/tmp/2.jpg".into()));
        let (first, second) = (picture(one.clone()), picture(two.clone()));
        assert_ne!(first.file_id, second.file_id);
        assert_eq!((source_of(first), source_of(second)), (Some(one.clone()), Some(two)));
        assert_eq!(picture(one).file_id, first.file_id);
        let of_library = ImageRef { file_id: MediaFileId(7), modified: Timestamp(0) };
        assert_eq!(source_of(of_library), None);
    }
}
