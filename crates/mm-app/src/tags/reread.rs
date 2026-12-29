//! What the library knows of a file whose tags the app has changed.

use std::sync::atomic::AtomicBool;

use mm_scan::modified_of;
use mm_scan::music::{album_facts, fill_in_disc, name_tracks};

use super::run::Place;
use crate::app::Core;

/// Stores the tags that are in the file now, and leaves the album as it is. A scan would take over what they say wherever
/// the library had its values from tags, and that is everything after a write: a restore would throw a match away.
pub fn read_again(core: &Core, place: &Place<'_>) -> mm_store::Result<()> {
    let is_known = store_tags(core, place)?;
    // The scan that follows has to do it.
    if is_known { Ok(()) } else { core.store.forget_file_time(place.root, &place.path) }
}

/// `false` when no album has the file, or it cannot be read.
fn store_tags(core: &Core, place: &Place<'_>) -> mm_store::Result<bool> {
    // Not the one in the record: the library may have been added anew, or the song moved.
    let id = core.store.album_of_file(place.root, &place.path)?;
    let Some(mut album) = id.map(|id| core.store.album(id)).transpose()?.flatten() else { return Ok(false) };
    let mut tracks = core.store.tracks(album.id)?;
    let found = tracks.iter_mut().find_map(|track| {
        let is_it = |file: &mm_domain::files::MediaFile| file.root_id == place.root && file.path == place.path;
        let file = track.files.iter().position(is_it)?;
        Some((track, file))
    });
    let Some((track, file)) = found else { return Ok(false) };
    let path = place.root_path.join(&place.path);
    // Its time first: if the file changes in between, the next scan notices.
    let read = || Some((path.metadata().ok()?, mm_probe::read_tags(&path, &AtomicBool::new(false)).ok()?));
    let Some((metadata, (tags, format))) = read() else { return Ok(false) };
    (track.tags, track.audio) = (tags, Some(format));
    let file = &mut track.files[file];
    (file.size, file.modified, file.missing) = (metadata.len(), modified_of(&metadata), false);
    name_tracks(&mut tracks);
    fill_in_disc(&mut tracks);
    album.tag_problems = album_facts(&album.folder, &tracks).tag_problems;
    core.store.save_albums(&[(album, tracks)])?;
    Ok(true)
}
