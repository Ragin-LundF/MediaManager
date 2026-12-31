//! Which albums a rename is for, and how they lie to the folders of their artists.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use mm_domain::ids::{AlbumId, ArtistId, ItemRef, RootId};
use mm_domain::music::{Album, Artist, TagProblem, Track, VARIOUS_ARTISTS, is_list, letters_of};
use mm_domain::profile::RenameTemplates;
use mm_domain::rename::RenamePlan;
use mm_naming::plan::{AlbumToRename, ArtistPlace, ExistingFiles, plan_albums};
use mm_scan::music::{artist_key, is_clear_name};
use mm_store::{Store, StoredAlbum};
use rayon::prelude::*;

use super::lists::{self, Lists};
use crate::Result;
use crate::items::{Scope, Target};

/// An artist stands for all their albums.
pub fn plan(
    store: &Store,
    scope: &Scope,
    targets: &[Target],
    templates: &RenameTemplates,
    existing: ExistingFiles,
    asks_disk: bool,
) -> Result<RenamePlan> {
    let library = scope.library.id;
    let mut all = store.stored_albums(library)?;
    all.retain(|album| !album.is_gone);
    let targets: HashSet<ItemRef> = targets.iter().map(Target::item).collect();
    let is_wanted = |album: &&StoredAlbum| {
        targets.contains(&ItemRef::Album(album.id)) || targets.contains(&ItemRef::Artist(album.artist_id))
    };
    let wanted: HashSet<AlbumId> = all.iter().filter(is_wanted).map(|album| album.id).collect();
    if wanted.is_empty() {
        return Ok(RenamePlan::default());
    }
    let artists: HashMap<ArtistId, Artist> =
        store.artists(library)?.into_iter().map(|artist| (artist.id, artist)).collect();
    let keys: HashMap<ArtistId, String> =
        artists.values().map(|artist| (artist.id, artist_key(&artist.metadata.name))).collect();
    let places = Places::new(&all, &keys, &wanted);
    let albums = all.par_iter().filter(|album| wanted.contains(&album.id)).filter_map(|known| {
        let load = || {
            let Some(album) = store.album(known.id)? else { return Ok(None) };
            let mut files = album.files.iter().filter(|file| !file.missing);
            let has_list = files.any(|file| is_list(&file.path.to_string_lossy()))
                || asks_disk && lists::has_list(&scope.library, album.root_id, &album.folder);
            Ok(Some((album, store.tracks(known.id)?, has_list)))
        };
        load().transpose()
    });
    let albums = albums.collect::<mm_store::Result<Vec<(Album, Vec<Track>, bool)>>>()?;
    let albums = albums.iter().filter_map(|(album, tracks, has_list)| {
        let artist = artists.get(&album.artist_id)?;
        Some(AlbumToRename { album, artist, tracks, place: places.of(album, artist, tracks), has_list: *has_list })
    });
    let folders = all.iter().map(|album| (album.id, album.root_id, album.folder.as_path())).collect::<Vec<_>>();
    let lists = Lists::new(&scope.library);
    let is_listed = |root, folder: &Path| asks_disk && lists.is_listed(root, folder);
    Ok(plan_albums(&albums.collect::<Vec<_>>(), templates, existing, &folders, &is_clear_name, &is_listed)?)
}

type Place<'a> = (RootId, &'a Path);

/// The albums at or below a folder.
#[derive(Default)]
struct Below {
    count: usize,
    wanted: usize,
    artists: HashSet<ArtistId>,
}

struct Places<'a> {
    keys: &'a HashMap<ArtistId, String>,
    below: HashMap<Place<'a>, Below>,
    /// Folders with the name of an artist in them, by the folder around them.
    named: HashMap<(Place<'a>, &'a str), &'a Path>,
    names: HashSet<&'a str>,
}

impl<'a> Places<'a> {
    fn new(all: &'a [StoredAlbum], keys: &'a HashMap<ArtistId, String>, wanted: &HashSet<AlbumId>) -> Self {
        let mut below: HashMap<Place, Below> = HashMap::new();
        let mut named = HashMap::new();
        for album in all {
            for folder in album.folder.ancestors() {
                let below = below.entry((album.root_id, folder)).or_default();
                below.count += 1;
                below.wanted += usize::from(wanted.contains(&album.id));
                below.artists.insert(album.artist_id);
            }
            let Some(key) = keys.get(&album.artist_id) else { continue };
            for folder in album.folder.ancestors().skip(1).filter(|folder| key_of(folder) == *key) {
                if let Some(around) = folder.parent() {
                    named.insert(((album.root_id, around), key.as_str()), folder);
                }
            }
        }
        Self { keys, below, named, names: keys.values().map(String::as_str).collect() }
    }

    fn of(&self, album: &Album, artist: &Artist, tracks: &[Track]) -> ArtistPlace {
        let folder = album.folder.as_path();
        let below = |folder| self.below.get(&(album.root_id, folder));
        let (Some(around), Some(key)) = (folder.parent(), self.keys.get(&artist.id)) else {
            return ArtistPlace::NotOneAlbum;
        };
        if below(folder).is_none_or(|below| below.count > 1)
            || album.tag_problems.contains(&TagProblem::SeveralAlbums) && !are_its_discs(album, tracks)
        {
            return ArtistPlace::NotOneAlbum;
        }
        // The albums of several artists have no folder of one.
        if artist.metadata.name == VARIOUS_ARTISTS {
            return ArtistPlace::Unclear;
        }
        if let Some(own) = around.ancestors().find(|folder| key_of(folder) == *key) {
            let is_whole = below(own).is_some_and(|below| below.artists.len() == 1 && below.wanted == below.count);
            return ArtistPlace::Own { folder: own.to_owned(), is_whole };
        }
        // `Foxes, The` with one album looks like a category, and a guest can lie in the folder of another artist.
        let is_category = below(around).is_some_and(|below| below.artists.len() > 1)
            && (around.as_os_str().is_empty()
                || around.file_name().is_some_and(|name| is_clear_name(&name.to_string_lossy())))
            && !around.ancestors().any(|folder| self.names.contains(key_of(folder).as_str()));
        if !is_category {
            return ArtistPlace::Unclear;
        }
        let beside = self.named.get(&((album.root_id, around), key.as_str()));
        beside.map_or(ArtistPlace::Missing, |folder| ArtistPlace::Beside(folder.to_path_buf()))
    }
}

/// Whether all tracks lie in folders of discs and their albums only say more than the title: `Dawn`, `Dawn - Bonus CD`.
fn are_its_discs(album: &Album, tracks: &[Track]) -> bool {
    let title = letters_of(&album.metadata.title);
    let is_same = |track: &Track| track.tags.album.as_ref().is_none_or(|name| letters_of(name).starts_with(&title));
    let mut files = tracks.iter().flat_map(|track| &track.files);
    !title.is_empty() && tracks.iter().all(is_same) && files.all(|file| file.path.parent() != Some(&album.folder))
}

/// Empty for the root.
fn key_of(folder: &Path) -> String {
    folder.file_name().map_or_default(|name| artist_key(&name.to_string_lossy()))
}
