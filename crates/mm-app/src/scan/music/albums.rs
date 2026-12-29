//! Builds albums from their tracks, `album.nfo` and names.

use std::path::Path;

use mm_domain::ids::{AlbumId, ItemRef};
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::ExternalId;
use mm_domain::music::{ALBUM_NFO, Album, AlbumMetadata, Track};
use mm_scan::AlbumGroup;
use mm_scan::music::{AlbumFacts, album_facts, fill_in_disc, name_tracks, share_an_album, title_of};

use super::{Known, audio_of};
use crate::jobs::Stop;
use crate::scan::nfo::{self, Note};
use crate::scan::{Import, files};

struct Imported {
    album: Album,
    tracks: Vec<Track>,
    notes: Vec<Note>,
}

/// `tracks`: those of each group, with their tags. What did not change is not stored again.
pub fn store(
    import: &Import,
    known: &mut Known,
    groups: &[AlbumGroup],
    ids: &[Option<AlbumId>],
    tracks: Vec<Vec<Track>>,
) -> Result<(), Stop> {
    let (store, job) = (&import.core.store, import.job);
    let (mut imported, mut loose, mut of_nobody) = (Vec::new(), Vec::new(), Vec::new());
    for ((group, id), mut tracks) in groups.iter().zip(ids).zip(tracks) {
        let label = group.folder.display().to_string();
        name_tracks(&mut tracks);
        if group.is_loose && !share_an_album(&tracks) {
            loose.extend(tracks);
            let is_news = |file: &&_| super::is_new_or_changed(file) || !import.index.owners(file).is_empty();
            let files = group.files.iter().filter(is_news);
            of_nobody.extend(files.map(|file| files::media_file(file, &[], import.root.id)));
        } else {
            match job.guard(&label, || build(import, known, group, *id, tracks)) {
                Some(Ok(album)) => imported.extend(album),
                Some(Err(error)) => import.report(&label, &error),
                None => {}
            }
        }
        job.advance(|| label);
    }
    let mut changed_loose = Vec::new();
    for track in loose {
        if store.track(track.id)?.as_ref() != Some(&track) {
            changed_loose.push(track);
        }
    }
    if imported.is_empty() && changed_loose.is_empty() && of_nobody.is_empty() {
        return Ok(());
    }
    store.save_files_of_nobody(&of_nobody)?;
    store.save_loose_tracks(&changed_loose)?;
    let albums: Vec<_> = imported.iter().map(|imported| (imported.album.clone(), imported.tracks.clone())).collect();
    let ids: Vec<_> = match store.save_albums(&albums) {
        Ok(ids) => ids.into_iter().map(Some).collect(),
        // One of them is the problem; the others can be stored.
        Err(_) => albums
            .iter()
            .map(|album| match store.save_albums(std::slice::from_ref(album)) {
                Ok(ids) => ids.first().copied(),
                Err(error) => {
                    import.report(&album.0.metadata.title, &error);
                    None
                }
            })
            .collect(),
    };
    let stored = ids.iter().zip(&imported);
    import.note(stored.filter_map(|(id, imported)| Some((ItemRef::Album((*id)?), &imported.notes[..]))))?;
    import.note_change();
    Ok(())
}

/// `None` when everything is as it was.
fn build(
    import: &Import,
    known: &mut Known,
    group: &AlbumGroup,
    id: Option<AlbumId>,
    mut tracks: Vec<Track>,
) -> mm_store::Result<Option<Imported>> {
    let store = &import.core.store;
    let stored = id.map(|id| store.album(id)).transpose()?.flatten();
    let old_tracks = if stored.is_some() { id.map(|id| store.tracks(id)).transpose()? } else { None };
    let mut old_tracks = old_tracks.unwrap_or_default();
    // Behind a folder that cannot be read right now.
    let is_away = |track: &&Track| {
        let is_away = |id| !import.index.is_gone(id) && !import.index.is_found(id);
        audio_of(track).is_some_and(|file| is_away(file.id) && file.path.starts_with(&group.folder))
    };
    tracks.extend(old_tracks.iter().filter(is_away).cloned());
    // The disc of some depends on the others.
    name_tracks(&mut tracks);
    fill_in_disc(&mut tracks);
    for track in &mut tracks {
        track.album_id = stored.as_ref().map(|album| album.id);
    }
    // The order decides between values that are there equally often. A rename does not change it.
    let place = |track: &Track| {
        let path = track.files.first().map(|file| file.path.clone());
        (track.disc, track.number, track.title.clone(), format!("{:?}", track.tags), path)
    };
    tracks.sort_by_cached_key(place);
    let facts_of = |tracks: &[Track]| stored.as_ref().map_or_default(|album| album_facts(&album.folder, tracks));
    // Older versions went by the names of the files.
    old_tracks.sort_by_cached_key(|track| track.files.first().map(|file| file.path.clone()));
    let older_facts = facts_of(&old_tracks);
    old_tracks.sort_by_cached_key(place);

    let facts = album_facts(&group.folder, &tracks);
    let old_facts = facts_of(&old_tracks);
    let artist_id = known.artist(import, &facts.artist)?;
    let old_files = stored.as_ref().map_or(&[][..], |album| &album.files);
    let mut album_files = files::merge(&group.files, old_files, import.root.id, &import.index, false);
    let is_nfo = |path: &Path| (is_named(path, ALBUM_NFO) && path.parent() == Some(&group.folder)).then_some(0);
    let candidates = nfo::candidates(&album_files, is_nfo);
    let (nfo, notes) =
        nfo::read_changed(&import.root.path, &mut album_files, &candidates, old_files, mm_nfo::music::read_album);

    let mut album = stored.clone().unwrap_or_else(|| Album {
        id: AlbumId::NEW,
        library_id: import.library.id,
        artist_id,
        root_id: import.root.id,
        folder: group.folder.clone(),
        metadata: AlbumMetadata::default(),
        locked: LockedFields::default(),
        tag_problems: Vec::new(),
        added: import.now,
        files: Vec::new(),
    });
    (album.root_id, album.artist_id) = (import.root.id, artist_id);
    album.folder.clone_from(&group.folder);
    album.files = album_files;
    let [old, older, new] = [&old_facts, &older_facts, &facts].map(|facts| from_files(facts, None));
    if let Some(nfo) = nfo {
        follow(&mut album.metadata, &[old, older], &new, &album.locked);
        merge_nfo(&mut album.metadata, without_disc(nfo.metadata), &new, &album.locked);
        nfo::lock(&mut album.locked, nfo.locked);
    } else if old != new {
        // What the NFO says goes first, also when only the tags are new.
        let read = || nfo::read_again(&import.root.path, &album.files, &candidates, mm_nfo::music::read_album);
        let nfo = stored.as_ref().and_then(|_| read()).map(|nfo| without_disc(nfo.metadata));
        let [old, older, new] = [&old_facts, &older_facts, &facts].map(|facts| from_files(facts, nfo.as_ref()));
        follow(&mut album.metadata, &[old, older], &new, &album.locked);
    }
    album.tag_problems = facts.tag_problems;

    let mut before = stored;
    if let Some(album) = &mut before {
        files::sort(&mut album.files);
    }
    let is_same = before.as_ref() == Some(&album) && old_tracks == tracks;
    Ok((!is_same).then_some(Imported { album, tracks, notes }))
}

fn without_disc(mut nfo: AlbumMetadata) -> AlbumMetadata {
    nfo.title = title_of(&nfo.title).to_owned();
    nfo
}

/// What a first scan stores for an album.
fn from_files(facts: &AlbumFacts, nfo: Option<&AlbumMetadata>) -> AlbumMetadata {
    let AlbumFacts { title, year, genres, labels, ids, .. } = facts.clone();
    let tags = AlbumMetadata { title, year, genres, labels, ids, ..AlbumMetadata::default() };
    let mut album = tags.clone();
    if let Some(nfo) = nfo {
        merge_nfo(&mut album, nfo.clone(), &tags, &LockedFields::default());
    }
    album
}

fn merge_nfo(album: &mut AlbumMetadata, nfo: AlbumMetadata, tags: &AlbumMetadata, locked: &LockedFields) {
    album.merge(nfo, locked);
    // Another id in the NFO throws out everything it does not say.
    follow(album, &[], tags, locked);
}

/// Takes over what the files say, where it is empty or came from them before. `old`: all that can have come from them.
fn follow(album: &mut AlbumMetadata, old: &[AlbumMetadata], new: &AlbumMetadata, locked: &LockedFields) {
    fn take<T: Clone + Default + PartialEq>(current: &mut T, new: &T, is_from_files: bool, is_locked: bool) {
        if !is_locked && (is_from_files || *current == T::default()) {
            current.clone_from(new);
        }
    }
    /// The order says nothing: several tracks have a part of it each.
    fn is_same_set(one: &[String], other: &[String]) -> bool {
        one.len() == other.len() && one.iter().all(|entry| other.contains(entry))
    }
    let is_locked = |field| locked.contains(field);
    let is_old = |is_same: &dyn Fn(&AlbumMetadata) -> bool| old.iter().any(is_same);
    let is_from_files = is_old(&|old| old.title == album.title);
    take(&mut album.title, &new.title, is_from_files, is_locked(LockableField::Title));
    let is_from_files = is_old(&|old| old.year == album.year);
    take(&mut album.year, &new.year, is_from_files, is_locked(LockableField::ReleaseDate));
    let is_from_files = is_old(&|old| is_same_set(&old.genres, &album.genres));
    take(&mut album.genres, &new.genres, is_from_files, is_locked(LockableField::Genres));
    let is_from_files = is_old(&|old| is_same_set(&old.labels, &album.labels));
    take(&mut album.labels, &new.labels, is_from_files, is_locked(LockableField::Studios));
    if !is_locked(LockableField::ExternalIds) {
        let old: Vec<_> = old.iter().flat_map(|old| &old.ids).cloned().collect();
        follow_ids(&mut album.ids, &old, &new.ids);
    }
}

/// Each provider for itself.
fn follow_ids(ids: &mut Vec<ExternalId>, old: &[ExternalId], new: &[ExternalId]) {
    ids.retain(|id| !old.contains(id) || new.contains(id));
    let is_missing = |id: &&ExternalId| ids.iter().all(|known| known.provider != id.provider);
    let missing: Vec<_> = new.iter().filter(is_missing).cloned().collect();
    ids.extend(missing);
}

pub fn is_named(path: &Path, name: &str) -> bool {
    path.file_name().and_then(|name| name.to_str()).is_some_and(|found| found.eq_ignore_ascii_case(name))
}
