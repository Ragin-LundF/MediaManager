//! Gives the artists their folders, with the images and `artist.nfo` in them. Which folder is whose depends on all albums
//! of the library, so this comes after them.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{ArtistId, ItemRef, RootId};
use mm_domain::jobs::{ErrorCode, ItemError};
use mm_domain::library::{Library, LibraryKind};
use mm_domain::music::{ARTIST_NFO, Artist, is_folder_of};
use mm_nfo::music::ArtistNfo;
use mm_parser::classify;
use mm_scan::music::{AlbumPlace, artist_folders, artist_key};
use mm_scan::{FileChange, FolderGroup, ScannedFile};
use mm_store::Store;
use rayon::prelude::*;

use super::albums::is_named;
use super::is_new_or_changed;
use crate::jobs::Stop;
use crate::scan::nfo::{self, Note};
use crate::scan::{Import, files};

type Place = (RootId, PathBuf);

/// `folders`: those above albums.
pub fn arrange(import: &Import, folders: &[FolderGroup]) -> Result<(), Stop> {
    let (core, job, library) = (import.core, import.job, import.library.id);
    let store = &core.store;
    let before = {
        let _changes = core.change_items();
        job.check()?;
        let before = store.artists(library)?;
        store.save_files_of_nobody(&news(import, folders)?)?;
        if store.tidy_music(library)? {
            import.note_change();
        }
        before
    };
    let old: HashMap<ArtistId, &[MediaFile]> =
        before.iter().map(|artist| (artist.id, artist.files.as_slice())).collect();
    let old_files = |artist: &Artist| old.get(&artist.id).copied().unwrap_or_default();

    // Read before anything is locked, so that nobody waits for a slow network drive.
    let wanted: Vec<Artist> =
        placed(store, import.library, &before)?.artists.into_iter().map(|(_, artist)| artist).collect();
    let read = |artist: Artist| {
        job.check()?;
        let read = read_nfo(import, &artist, old_files(&artist));
        Ok((artist.id, (artist, read)))
    };
    let read: Result<HashMap<_, _>, Stop> =
        super::tags::Reader::new().run(|| wanted.into_par_iter().map(read).collect());
    let mut read = read?;

    let _changes = core.change_items();
    job.check()?;
    let Placed { artists, homes } = placed(store, import.library, &before)?;
    let (mut changed, mut notes, mut left_alone) = (Vec::new(), Vec::new(), Vec::new());
    for (stored, mut artist) in artists {
        let is_kept = |file: &MediaFile| artist.files.iter().any(|kept| kept.id == file.id);
        left_alone.extend(stored.files.iter().filter(|file| !file.missing && !is_kept(file)).cloned());
        let as_read = |(before, _): &(Artist, Nfo)| before.home == artist.home && before.files == artist.files;
        let nfo = match read.remove(&artist.id).filter(as_read) {
            Some((_, nfo)) => nfo,
            None => read_nfo(import, &artist, old_files(&artist)),
        };
        artist.files = nfo.files;
        if let Some(mut found) = nfo.found {
            // The tags say who it is; the file only knows how to spell it.
            if artist_key(&found.metadata.name) != artist_key(&artist.metadata.name) {
                found.metadata.name.clear();
            }
            artist.metadata.merge(found.metadata, &artist.locked);
            nfo::lock(&mut artist.locked, found.locked);
        }
        if artist != stored {
            changed.push(artist);
            notes.push(nfo.notes);
        }
    }
    if !changed.is_empty() {
        store.save_files_of_nobody(&left_alone)?;
        store.save_artists(&changed)?;
        import.note_change();
    }
    for (artist, notes) in changed.iter().zip(&notes) {
        if let Some((root, _)) = artist.home {
            import.note_in(root, std::iter::once((ItemRef::Artist(artist.id), notes.as_slice())))?;
        }
    }
    report_categories(import, folders, &homes, &before);
    Ok(())
}

/// Files that are not stored yet as those of a folder above albums.
fn news(import: &Import, folders: &[FolderGroup]) -> mm_store::Result<Vec<MediaFile>> {
    let (store, library) = (&import.core.store, import.library.id);
    let gone: HashSet<_> =
        store.stored_albums(library)?.into_iter().filter(|album| album.is_gone).map(|album| album.id).collect();
    let album_of = store.albums_of_tracks(library)?;
    // The cover of an album becomes a file of the folder above others when a second album comes into it. An album whose
    // tracks were deleted keeps its files.
    let is_settled = |owner: &ItemRef| match owner {
        ItemRef::Album(album) => gone.contains(album),
        ItemRef::Track(track) => album_of.get(track).copied().flatten().is_some_and(|album| gone.contains(&album)),
        _ => true,
    };
    let is_news = |file: &&ScannedFile| match import.index.owners(file) {
        // The first album in a folder makes its image one of the artist.
        [] => is_new_or_changed(file) || import.index.role(file) != Some(&file.role),
        owners => is_new_or_changed(file) || !owners.iter().all(is_settled),
    };
    let found = folders.iter().flat_map(|folder| &folder.files).filter(is_news);
    Ok(found.map(|file| files::media_file(file, &[], import.root.id)).collect())
}

struct Placed {
    /// As they are stored, and with the folder and files they should have.
    artists: Vec<(Artist, Artist)>,
    homes: HashSet<Place>,
}

/// Gives the artists the folders that a scan would, after albums have moved, and returns those with another one: files
/// can lie there. `None` when only a scan can tell what is in them.
pub(crate) fn place_again(store: &Store, library: &Library) -> mm_store::Result<Option<Vec<Artist>>> {
    let artists = placed(store, library, &store.artists(library.id)?)?.artists;
    let has_news =
        |(old, new): &(Artist, Artist)| new.files.iter().any(|file| old.files.iter().all(|known| known.id != file.id));
    if artists.iter().any(has_news) {
        return Ok(None);
    }
    let changed = artists.into_iter().filter(|(old, new)| old.home != new.home || old.files.len() != new.files.len());
    let (old, new): (Vec<_>, Vec<_>) = changed.unzip();
    let is_kept =
        |file: &MediaFile| new.iter().flat_map(|artist: &Artist| &artist.files).any(|kept| kept.id == file.id);
    let left: Vec<_> =
        old.iter().flat_map(|artist| &artist.files).filter(|file| !file.missing && !is_kept(file)).cloned().collect();
    store.save_files_of_nobody(&left)?;
    store.save_artists(&new)?;
    Ok(Some(new))
}

/// Whether an image or `artist.nfo` lies in the folder of the artist that the library does not know: a scan does not
/// tell of files in a folder without albums.
pub(crate) fn has_unknown_files(library: &Library, artist: &Artist) -> bool {
    let Some((root, folder)) = &artist.home else { return false };
    let root = library.roots.iter().find(|known| known.id == *root);
    let entries = root.and_then(|root| fs::read_dir(root.path.join(folder)).ok()).into_iter().flatten().flatten();
    let mut names = entries.filter_map(|entry| entry.file_name().into_string().ok());
    names.any(|name| {
        let is_of_artist = name.eq_ignore_ascii_case(ARTIST_NFO)
            || matches!(classify(&name, LibraryKind::Music), FileRole::Artwork(_));
        is_of_artist && artist.files.iter().all(|file| file.path != folder.join(&name))
    })
}

fn placed(store: &Store, library: &Library, before: &[Artist]) -> mm_store::Result<Placed> {
    let homes = homes(store, library, before)?;
    let mut files: HashMap<Place, Vec<MediaFile>> = HashMap::new();
    let is_of_artist = |file: &MediaFile| is_named(&file.path, ARTIST_NFO) || matches!(file.role, FileRole::Artwork(_));
    for file in store.files_above_albums(library.id)?.into_iter().filter(is_of_artist) {
        let folder = file.path.parent().unwrap_or(Path::new("")).to_owned();
        files.entry((file.root_id, folder)).or_default().push(file);
    }
    let place = |stored: Artist| {
        let home = homes.first.get(&artist_key(&stored.metadata.name)).cloned();
        let mut own = home.as_ref().and_then(|home| files.remove(home)).unwrap_or_default();
        files::sort(&mut own);
        (stored.clone(), Artist { home, files: own, ..stored })
    };
    Ok(Placed { artists: store.artists(library.id)?.into_iter().map(place).collect(), homes: homes.all })
}

struct Homes {
    /// By the key of the artist. One with several folders has its files in the first.
    first: HashMap<String, Place>,
    all: HashSet<Place>,
}

/// An artist stays in the folder it has while that is still one of its own, and not worse than another one.
fn homes(store: &Store, library: &Library, artists: &[Artist]) -> mm_store::Result<Homes> {
    let keys: HashMap<_, _> =
        store.artists(library.id)?.into_iter().map(|artist| (artist.id, artist_key(&artist.metadata.name))).collect();
    let mut albums: HashMap<RootId, Vec<AlbumPlace>> = HashMap::new();
    for album in store.stored_albums(library.id)?.into_iter().filter(|album| !album.is_gone) {
        let Some(artist) = keys.get(&album.artist_id).cloned() else { continue };
        albums.entry(album.root_id).or_default().push(AlbumPlace { folder: album.folder, artist });
    }
    let mut homes = Homes { first: HashMap::new(), all: HashSet::new() };
    let mut owners: HashSet<(String, Place)> = HashSet::new();
    for root in &library.roots {
        for (folder, key) in artist_folders(albums.get(&root.id).map_or(&[], Vec::as_slice)) {
            let place = (root.id, folder);
            homes.first.entry(key.clone()).or_insert_with(|| place.clone());
            homes.all.insert(place.clone());
            owners.insert((key, place));
        }
    }
    for artist in artists {
        let key = artist_key(&artist.metadata.name);
        let has_name = |home: &Place| is_folder_of(&home.1, &artist.metadata.name);
        let is_better = homes.first.get(&key).is_some_and(has_name);
        let stays = |home: &Place| owners.contains(&(key.clone(), home.clone())) && (has_name(home) || !is_better);
        if let Some(home) = artist.home.clone().filter(stays) {
            homes.first.insert(key, home);
        }
    }
    Ok(homes)
}

struct Nfo {
    /// Of the artist; one that could not be read is noted in it.
    files: Vec<MediaFile>,
    found: Option<ArtistNfo>,
    notes: Vec<Note>,
}

fn read_nfo(import: &Import, artist: &Artist, old_files: &[MediaFile]) -> Nfo {
    let mut files = artist.files.clone();
    let root = artist.home.as_ref().and_then(|(id, _)| import.library.roots.iter().find(|root| root.id == *id));
    let Some(root) = root else { return Nfo { files, found: None, notes: Vec::new() } };
    let candidates = nfo::candidates(&files, |path| is_named(path, ARTIST_NFO).then_some(0));
    let (found, notes) = nfo::read_changed(&root.path, &mut files, &candidates, old_files, mm_nfo::music::read_artist);
    Nfo { files, found, notes }
}

/// Jellyfin writes an `artist.nfo` into every folder above albums. It stays as it is, but the user should know: once, when
/// it is new or when its folder was the one of an artist until now.
fn report_categories(import: &Import, folders: &[FolderGroup], homes: &HashSet<Place>, before: &[Artist]) {
    for folder in folders.iter().filter(|folder| !folder.folder.as_os_str().is_empty()) {
        let place = (import.root.id, folder.folder.clone());
        if homes.contains(&place) {
            continue;
        }
        let was_home = before.iter().any(|artist| artist.home.as_ref() == Some(&place));
        let is_told = |file: &&ScannedFile| {
            file.path.parent() == Some(&folder.folder)
                && is_named(&file.path, ARTIST_NFO)
                && (was_home || file.change == FileChange::New)
        };
        for file in folder.files.iter().filter(is_told) {
            let label = file.path.display().to_string();
            import.job.report(ItemError { item: None, label, code: ErrorCode::NotAnArtist });
        }
    }
}
