use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::{AlbumId, ItemRef, RootId};
use mm_domain::music::{ARTIST_NFO, TagProblem, Track, names_a_disc};
use mm_domain::rename::ConflictReason;

use super::unit::Unit;
use super::{AlbumToRename, ArtistPlace};
use crate::paths::{file_name, is_same_spelling, path_key, stem, strip_base};
use crate::template::{AlbumValues, ArtistValues, Templates, TrackValues};

pub struct Names<'a> {
    /// All albums by their folder, as a [`path_key`].
    pub folders: HashMap<(RootId, String), AlbumId>,
    /// Whether a scan knows a folder with this name as an album or artist.
    pub is_clear: &'a dyn Fn(&str) -> bool,
    /// Whether a playlist outside the folder points into it.
    pub is_listed: &'a dyn Fn(RootId, &Path) -> bool,
    /// Folders of artists that cannot get another name.
    pub staying: HashSet<(RootId, PathBuf)>,
}

/// Adds each artist whose folder gets another name as one unit, and one unit for each album with its tracks.
pub fn add_units(albums: &[AlbumToRename], templates: &Templates, names: &Names, units: &mut Vec<Unit>) {
    // The folders of the artists as they are, with the new ones and the units that move them.
    let mut artists: HashMap<_, (PathBuf, usize)> = HashMap::new();
    for input in albums {
        let ArtistPlace::Own { folder, is_whole: true } = &input.place else { continue };
        let key = (input.album.root_id, folder.as_path());
        let stays = names.staying.contains(&(input.album.root_id, folder.clone()));
        if templates.artist_folder.is_empty() || stays || artists.contains_key(&key) {
            continue;
        }
        let mut unit = Unit::new(ItemRef::Artist(input.artist.id), input.album.root_id);
        let new = artist_folder(input, folder.parent().unwrap_or(Path::new("")), templates);
        if !is_same_spelling(&new, folder) {
            check_name(&mut unit, &new, names);
        }
        unit.add(0, folder.clone(), new.clone());
        check_lists(&mut unit, folder, names);
        if !unit.is_empty() {
            artists.insert(key, (new, units.len()));
            units.push(unit);
        }
    }
    for input in albums {
        let artist = match &input.place {
            ArtistPlace::Own { folder, .. } => artists.get(&(input.album.root_id, folder.as_path())),
            _ => None,
        };
        if let Some(mut unit) = album_unit(input, templates, names, artist.map(|(folder, _)| folder.as_path())) {
            unit.parent = artist.map(|(_, unit)| *unit);
            units.push(unit);
        }
    }
}

fn artist_folder(input: &AlbumToRename, parent: &Path, templates: &Templates) -> PathBuf {
    PathBuf::from(templates.artist_folder.render(&ArtistValues { name: &input.artist.metadata.name, parent }))
}

fn check_name(unit: &mut Unit, folder: &Path, names: &Names) {
    if folder.as_os_str().is_empty() {
        unit.conflict(folder, ConflictReason::EmptyName);
    } else if !(names.is_clear)(&file_name(folder)) {
        unit.conflict(folder, ConflictReason::MisleadingName);
    }
}

fn check_lists(unit: &mut Unit, folder: &Path, names: &Names) {
    if unit.steps().next().is_some() && (names.is_listed)(unit.root, folder) {
        unit.conflict(folder, ConflictReason::Listed);
    }
}

/// The moves of an album; `None` when all names are right. `artist`: where the folder of its artist is by then.
fn album_unit(input: &AlbumToRename, templates: &Templates, names: &Names, artist: Option<&Path>) -> Option<Unit> {
    let AlbumToRename { album, tracks, place, .. } = input;
    let mut unit = Unit::new(ItemRef::Album(album.id), album.root_id);
    if matches!(place, ArtistPlace::NotOneAlbum) {
        unit.conflict(&album.folder, ConflictReason::NotOneAlbum);
        return Some(unit);
    }
    let values = || AlbumValues { artist: &input.artist.metadata.name, album };
    // With the folder of the artist, everything in it has moved.
    let current = match (place, artist) {
        (ArtistPlace::Own { folder, .. }, Some(artist)) => {
            artist.join(album.folder.strip_prefix(folder).unwrap_or(&album.folder))
        }
        _ => album.folder.clone(),
    };
    let parent = current.parent().unwrap_or(Path::new(""));
    let mut own_nfo = None;
    let parent = match place {
        ArtistPlace::Missing if !templates.artist_folder.is_empty() => {
            let new = artist_folder(input, parent, templates);
            check_name(&mut unit, &new, names);
            // The folder of the album becomes the one of the artist.
            if is_same_spelling(&new, &current) {
                own_nfo = album.files.iter().find(|file| {
                    let name = file.path.strip_prefix(&album.folder).ok().and_then(Path::to_str);
                    !file.missing && name.is_some_and(|name| name.eq_ignore_ascii_case(ARTIST_NFO))
                });
            }
            new
        }
        ArtistPlace::Beside(folder) => folder.clone(),
        _ => parent.to_owned(),
    };
    let name =
        if templates.album_folder.is_empty() { file_name(&current) } else { templates.album_folder.render(&values()) };
    if name.is_empty() {
        unit.conflict(&album.folder, ConflictReason::EmptyName);
        return Some(unit);
    }
    let folder = parent.join(&name);
    let folder = if is_same_spelling(&folder, &current) { current.clone() } else { folder };
    if folder != current {
        check_name(&mut unit, &folder, names);
        if names_a_disc(&file_name(&current)) && !names_a_disc(&file_name(&folder)) {
            unit.conflict(&album.folder, ConflictReason::LosesDisc);
        }
        // It would be a part of that album.
        let around = folder.ancestors().skip(1).filter(|around| !current.starts_with(around));
        let mut albums = around.filter_map(|around| names.folders.get_key_value(&(album.root_id, path_key(around))));
        if let Some(((_, around), _)) = albums.find(|(_, id)| **id != album.id) {
            unit.conflict(Path::new(around), ConflictReason::NotOneAlbum);
        }
    }
    unit.add(0, current.clone(), folder.clone());
    if let Some(name) = own_nfo.and_then(|file| file.path.file_name()) {
        unit.add(1, folder.join(name), current.join(name));
    }

    // The names of its tracks are all that is left of the discs.
    let is_unclear = album.tag_problems.contains(&TagProblem::DiscUnknown);
    if !templates.track_file.is_empty() && !input.has_list && !is_unclear {
        let discs: HashSet<_> = tracks.iter().filter_map(|track| track.disc).collect();
        let name_of = |track: &Track| {
            let is_flat = audio_of(track).is_some_and(|file| file.path.parent() == Some(&album.folder));
            let disc = track.disc.filter(|_| is_flat && discs.len() > 1);
            let name = templates.track_file.render(&TrackValues { album: values(), track, disc });
            let is_only_in_name = track.tags.disc.is_none() && audio_of(track).is_some_and(|file| file.part.is_none());
            let is_kept = disc.is_none_or(|disc| !is_only_in_name || has_disc(&name, disc, track.number));
            if is_kept { name } else { audio_of(track).map_or_default(|file| stem(&file_name(&file.path)).to_owned()) }
        };
        add_tracks(input, &folder, name_of, &mut unit);
    }
    check_lists(&mut unit, &album.folder, names);
    (!unit.is_empty()).then_some(unit)
}

/// Whether a scan reads the disc from the name again.
fn has_disc(name: &str, disc: u32, number: Option<u32>) -> bool {
    let Some(number) = number else { return false };
    let rest = [format!("{disc}-{number:02}"), format!("{disc}{number:02}")]
        .iter()
        .find_map(|start| name.strip_prefix(start.as_str()));
    rest.is_some_and(|rest| !rest.starts_with(|next: char| next.is_ascii_digit()))
}

fn audio_of(track: &Track) -> Option<&MediaFile> {
    track.files.iter().find(|file| file.role == FileRole::Audio && !file.missing)
}

/// Tracks keep their folders, so discs stay as they are. `folder` is the new one of the album.
fn add_tracks(input: &AlbumToRename, folder: &Path, name_of: impl Fn(&Track) -> String, unit: &mut Unit) {
    let AlbumToRename { album, tracks, .. } = input;
    // Without its tags, the name of a track is all there is to know it by.
    let is_known = |track: &&Track| track.audio.is_some() && track.tags.title.is_some() && track.tags.number.is_some();
    let mut names: Vec<(&Path, String, String)> = Vec::new();
    for track in *tracks {
        let Some(audio) = audio_of(track) else { continue };
        let old = stem(&file_name(&audio.path)).to_owned();
        let new = if is_known(&track) { name_of(track) } else { old.clone() };
        if new.is_empty() {
            unit.conflict(&audio.path, ConflictReason::EmptyName);
        }
        names.push((&audio.path, old, new));
    }
    let files = tracks.iter().flat_map(|track| &track.files).chain(&album.files);
    for file in files.filter(|file| !file.missing) {
        let Ok(relative) = file.path.strip_prefix(&album.folder) else { continue };
        let name = file_name(&file.path);
        let is_beside = |path: &Path| path.parent() == file.path.parent();
        let new = if file.role == FileRole::Audio {
            let track = names.iter().find(|(path, ..)| *path == file.path);
            track.map(|(_, old, new)| format!("{new}{}", &name[old.len()..]))
        } else if matches!(file.role, FileRole::Nfo | FileRole::Artwork(_)) {
            None
        } else {
            // The longest name says the most: `Song.Live.lrc` is not the one of `Song.flac`.
            let ending = |old: &str| strip_base(&name, old).filter(|ending| ending.starts_with('.'));
            let tracks = names.iter().filter(|(path, ..)| is_beside(path));
            let track = tracks.filter_map(|(_, old, new)| Some((old.len(), format!("{new}{}", ending(old)?))));
            track.max_by_key(|(length, _)| *length).map(|(_, new)| new)
        };
        if let Some(new) = new {
            unit.add(1, folder.join(relative), folder.join(relative).with_file_name(new));
        }
    }
}
