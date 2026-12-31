//! Covers inside the audio files of an album: no service has to be asked for them.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, ErrorKind};
use std::sync::atomic::AtomicBool;

use mm_domain::artwork::{ArtworkCandidate, ArtworkKind, EMBEDDED};
use mm_domain::files::FileRole;
use mm_domain::ids::MediaFileId;
use mm_domain::metadata::Provider;
use mm_domain::music::Album;
use mm_files::{DownloadedImage, ImageError};
use mm_probe::{PictureKind, read_pictures};
use rayon::prelude::*;

use crate::app::Core;

/// Shorter ones are taken only when the services have none.
const GOOD_SIDE: u32 = 500;

#[derive(Debug)]
pub struct Cover {
    kind: PictureKind,
    pub candidate: ArtworkCandidate,
}

impl Cover {
    pub fn is_good(&self) -> bool {
        let side = self.candidate.width.min(self.candidate.height);
        side.is_some_and(|side| side >= GOOD_SIDE)
    }
}

/// Every different picture once: front covers first, then those of the most tracks. A file that cannot be read has none.
pub fn covers(core: &Core, album: &Album) -> mm_store::Result<Vec<Cover>> {
    let tracks = core.store.tracks(album.id)?;
    let files = tracks.iter().flat_map(|track| &track.files);
    let files: Vec<_> = files.filter(|file| file.role == FileRole::Audio && !file.missing).collect();
    let found = files.par_iter().map(|file| {
        let Some(path) = core.store.file_path(file.id)? else { return Ok(Vec::new()) };
        let pictures = read_pictures(&path, &AtomicBool::new(false)).unwrap_or_else(|error| {
            tracing::debug!(%error, path = %path.display(), "no pictures");
            Vec::new()
        });
        let covers = pictures.into_iter().filter_map(|picture| {
            let url = format!("{EMBEDDED}:{}:{:016x}", file.id.0, hash_of(&picture.bytes));
            let image = DownloadedImage::from_bytes(picture.bytes).ok()?;
            let candidate = ArtworkCandidate {
                kind: ArtworkKind::Poster,
                provider: Provider::Other(EMBEDDED.to_owned()),
                url,
                preview_url: None,
                width: Some(image.width),
                height: Some(image.height),
                language: None,
                votes: 1,
            };
            Some(Cover { kind: picture.kind, candidate })
        });
        Ok(covers.collect())
    });
    let mut covers: Vec<Cover> = Vec::new();
    for cover in found.collect::<mm_store::Result<Vec<Vec<Cover>>>>()?.into_iter().flatten() {
        let hash = |cover: &Cover| cover.candidate.url.rsplit(':').next().map(str::to_owned);
        match covers.iter_mut().find(|known| hash(known) == hash(&cover)) {
            Some(known) => {
                known.candidate.votes += 1;
                known.kind = known.kind.min(cover.kind);
            }
            None => covers.push(cover),
        }
    }
    covers.sort_by_key(|cover| (cover.kind, u32::MAX - cover.candidate.votes));
    Ok(covers)
}

/// The one to take without asking. `None` when the user has to choose.
pub fn clear(mut covers: Vec<Cover>) -> Option<Cover> {
    let best = covers.first()?.kind;
    let is_clear = best != PictureKind::Another && covers.iter().filter(|cover| cover.kind == best).count() == 1;
    is_clear.then(|| covers.swap_remove(0))
}

/// An image of a candidate, from wherever it is.
pub async fn load(core: &Core, url: &str) -> std::result::Result<DownloadedImage, ImageError> {
    match url.strip_prefix(EMBEDDED).and_then(|place| place.strip_prefix(':')) {
        Some(place) => read(core, place),
        None => core.services.download(url).await,
    }
}

fn read(core: &Core, place: &str) -> std::result::Result<DownloadedImage, ImageError> {
    let (file, hash) = place.split_once(':').ok_or(ImageError::InvalidUrl)?;
    let file = MediaFileId(file.parse().map_err(|_| ImageError::InvalidUrl)?);
    let hash = u64::from_str_radix(hash, 16).map_err(|_| ImageError::InvalidUrl)?;
    let gone = || ImageError::Io(io::Error::from(ErrorKind::NotFound));
    let path = core.store.file_path(file).ok().flatten().ok_or_else(gone)?;
    let pictures = read_pictures(&path, &AtomicBool::new(false)).map_err(|error| match error {
        mm_probe::TagError::Io(error) => ImageError::Io(error),
        _ => ImageError::Unreadable,
    })?;
    // The tags may have changed since.
    let picture = pictures.into_iter().find(|picture| hash_of(&picture.bytes) == hash).ok_or_else(gone)?;
    DownloadedImage::from_bytes(picture.bytes)
}

fn hash_of(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}
