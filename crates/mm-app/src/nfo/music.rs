use std::path::Path;

use mm_domain::files::MediaFile;
use mm_domain::ids::ItemRef;
use mm_domain::jobs::{ErrorCode, ItemError};
use mm_domain::music::{ALBUM_NFO, ARTIST_NFO, Album, Artist, Track};
use mm_naming::names::reads_music_nfo;
use mm_nfo::music::{AlbumNfo, ArtistNfo, read_album, read_artist, write_album, write_artist};

use super::{NfoMode, Writer};
use crate::app::Core;
use crate::items::{Scope, problem};

/// Stores an album, and writes its `album.nfo` first when `mode` says so. Gives what went wrong with the file; the album
/// is stored nevertheless.
pub fn save_music_album(
    core: &Core,
    scope: &Scope,
    mut album: Album,
    tracks: Vec<Track>,
    mode: NfoMode,
) -> mm_store::Result<Vec<ItemError>> {
    let mut problems = Vec::new();
    let title = album.metadata.title.clone();
    core.note_title(&title);
    if writes(core, scope, mode)
        && let Err(code) = write_album_file(core, scope, &mut album, mode)?
    {
        problems.push(problem(ItemRef::Album(album.id), &title, code));
    }
    core.store.save_albums(&[(album, tracks)])?;
    Ok(problems)
}

/// The same for an artist and `artist.nfo`.
pub fn save_music_artist(
    core: &Core,
    scope: &Scope,
    mut artist: Artist,
    mode: NfoMode,
) -> mm_store::Result<Vec<ItemError>> {
    let mut problems = Vec::new();
    let name = artist.metadata.name.clone();
    core.note_title(&name);
    if writes(core, scope, mode)
        && let Err(code) = write_artist_file(core, scope, &mut artist, mode)?
    {
        problems.push(problem(ItemRef::Artist(artist.id), &name, code));
    }
    core.store.save_artists(&[artist])?;
    Ok(problems)
}

fn writes(core: &Core, scope: &Scope, mode: NfoMode) -> bool {
    mode.writes(core, scope) && reads_music_nfo(scope.profile())
}

/// Only who asked for a file wants to know that it has no place.
fn without_folder(mode: NfoMode) -> Result<(), ErrorCode> {
    if mode == NfoMode::Auto { Ok(()) } else { Err(ErrorCode::NoOwnFolder) }
}

fn write_album_file(
    core: &Core,
    scope: &Scope,
    album: &mut Album,
    mode: NfoMode,
) -> mm_store::Result<Result<(), ErrorCode>> {
    if !core.store.album_has_own_folder(album)? {
        return Ok(without_folder(mode));
    }
    let root = match scope.open_root(album.root_id) {
        Ok(root) => root,
        Err(error) => return Ok(Err(error.code())),
    };
    let writer = Writer { core, scope, root: &root, root_id: album.root_id, mode };
    let nfo = AlbumNfo { metadata: album.metadata.clone(), locked: album.locked.all, ..AlbumNfo::default() };
    let is_damaged = |bytes: &[u8]| read_album(bytes).map(|read| read.damaged);
    let name = known_name(&album.folder, ALBUM_NFO, &album.files);
    let render = |old: Option<&[u8]>, options: &_| write_album(&nfo, old, options);
    Ok(writer.write(&album.folder, &name, &mut album.files, is_damaged, render))
}

fn write_artist_file(
    core: &Core,
    scope: &Scope,
    artist: &mut Artist,
    mode: NfoMode,
) -> mm_store::Result<Result<(), ErrorCode>> {
    let is_own = core.store.artist_has_own_folder(artist)?;
    let Some((root_id, folder)) = artist.home.clone().filter(|_| is_own) else { return Ok(without_folder(mode)) };
    let root = match scope.open_root(root_id) {
        Ok(root) => root,
        Err(error) => return Ok(Err(error.code())),
    };
    let writer = Writer { core, scope, root: &root, root_id, mode };
    let nfo = ArtistNfo { metadata: artist.metadata.clone(), locked: artist.locked.all, ..ArtistNfo::default() };
    let is_damaged = |bytes: &[u8]| read_artist(bytes).map(|read| read.damaged);
    let name = known_name(&folder, ARTIST_NFO, &artist.files);
    let render = |old: Option<&[u8]>, options: &_| write_artist(&nfo, old, options);
    Ok(writer.write(&folder, &name, &mut artist.files, is_damaged, render))
}

/// The name of the file that is there already. The case can differ, and some drives would keep both.
fn known_name(folder: &Path, name: &str, files: &[MediaFile]) -> String {
    let is_same = |found: &&str| found.eq_ignore_ascii_case(name);
    let present = files.iter().filter(|file| file.path.parent() == Some(folder) && !file.missing);
    let found = present.filter_map(|file| file.path.file_name()?.to_str()).find(is_same);
    found.unwrap_or(name).to_owned()
}
