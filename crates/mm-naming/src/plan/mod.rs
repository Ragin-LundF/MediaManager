//! Rename plans: every file operation a rename will do, in order, with its conflicts.
//!
//! Each item becomes a unit of moves ([`movies`], [`shows`], [`albums`]); [`resolve`] puts the units into an order in
//! which no move hits an existing file, and reports the ones for which there is none.

mod albums;
mod movies;
mod resolve;
mod shows;
mod sidecars;
mod tree;
mod unit;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use mm_domain::ids::{AlbumId, ItemRef, RootId};
use mm_domain::movies::Movie;
use mm_domain::music::{Album, Artist, Track};
use mm_domain::profile::RenameTemplates;
use mm_domain::rename::{ItemRename, RenameOperation, RenamePlan};
use mm_domain::tv::{Episode, Season, Show};

use crate::paths::path_key;
use crate::template::{TemplateError, Templates};
use tree::Tree;

/// The files known to be in the library roots. The more it knows, the more conflicts the preview shows.
#[derive(Debug, Default)]
pub struct ExistingFiles(Tree);

impl ExistingFiles {
    /// `path` is relative to the root.
    pub fn insert(&mut self, root: RootId, path: &Path) {
        self.0.insert(root, path);
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MovieToRename<'a> {
    pub movie: &'a Movie,
    /// Name of its set and place in it, counted from 1.
    pub set: Option<(&'a str, Option<u32>)>,
    /// The folder template names one folder, which goes where the movie is now instead of into the root.
    pub stays_beside_others: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct ShowToRename<'a> {
    pub show: &'a Show,
    pub seasons: &'a [Season],
    /// The episodes to rename.
    pub episodes: &'a [Episode],
}

/// How an album lies to the folder of its artist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtistPlace {
    /// In a folder with the name of the artist. `is_whole`: every album in it is to be renamed, so it can be too.
    Own { folder: PathBuf, is_whole: bool },
    /// Among albums of others, with the folder of its artist next to it.
    Beside(PathBuf),
    /// Among albums of others, and the artist has no folder there.
    Missing,
    /// The folder around it stays, because it is not clear whose it is.
    Unclear,
    /// Its folder has other albums or their tracks in it.
    NotOneAlbum,
}

#[derive(Debug, Clone)]
pub struct AlbumToRename<'a> {
    pub album: &'a Album,
    pub artist: &'a Artist,
    pub tracks: &'a [Track],
    pub place: ArtistPlace,
    /// It has a file with the names of its tracks in it, so they stay.
    pub has_list: bool,
}

/// Plans the renames of movies. The files of the movies need not be in `existing`.
///
/// The folder template gives the whole path below the root; `${parent}` keeps the folders a movie is in now.
///
/// # Errors
/// A template of the profile is invalid.
pub fn plan_movies(
    movies: &[MovieToRename],
    templates: &RenameTemplates,
    existing: ExistingFiles,
) -> Result<RenamePlan, TemplateError> {
    let templates = Templates::parse(templates)?;
    let mut tree = existing.0;
    for MovieToRename { movie, .. } in movies {
        tree.insert_files(&movie.files);
    }
    let units = movies.iter().filter_map(|movie| movies::unit_of(movie, &templates, &tree)).collect();
    Ok(resolve::resolve(units, tree))
}

/// Plans the renames of shows with their seasons and episodes. Their files need not be in `existing`.
///
/// # Errors
/// A template of the profile is invalid.
pub fn plan_shows(
    shows: &[ShowToRename],
    templates: &RenameTemplates,
    existing: ExistingFiles,
) -> Result<RenamePlan, TemplateError> {
    let templates = Templates::parse(templates)?;
    let mut tree = existing.0;
    for ShowToRename { show, seasons, episodes } in shows {
        tree.insert_files(&show.files);
        seasons.iter().for_each(|season| tree.insert_files(&season.files));
        episodes.iter().for_each(|episode| tree.insert_files(&episode.files));
    }
    let mut units = Vec::new();
    for show in shows {
        shows::add_units(show, &templates, &tree, &mut units);
    }
    Ok(resolve::resolve(units, tree))
}

/// Plans the renames of albums with their tracks, and of the folders of their artists. Their files need not be in
/// `existing`.
///
/// `folders`: those of all albums, so that none gets into another one. `is_clear`: whether a scan knows a folder with
/// this name as an album or artist. `is_listed`: whether a playlist outside a folder points into it, so that it stays.
///
/// # Errors
/// A template of the profile is invalid.
pub fn plan_albums(
    albums: &[AlbumToRename],
    templates: &RenameTemplates,
    existing: ExistingFiles,
    folders: &[(AlbumId, RootId, &Path)],
    is_clear: &dyn Fn(&str) -> bool,
    is_listed: &dyn Fn(RootId, &Path) -> bool,
) -> Result<RenamePlan, TemplateError> {
    let templates = Templates::parse(templates)?;
    let mut tree = existing.0;
    for AlbumToRename { album, tracks, .. } in albums {
        tree.insert_files(&album.files);
        tracks.iter().for_each(|track| tree.insert_files(&track.files));
    }
    let folders = folders.iter().map(|(id, root, folder)| ((*root, path_key(folder)), *id)).collect();
    let mut names = albums::Names { folders, is_clear, is_listed, staying: HashSet::new() };
    let mut stuck = Vec::new();
    // The albums of an artist whose folder cannot be renamed get their names where they are.
    loop {
        let mut units = Vec::new();
        albums::add_units(albums, &templates, &names, &mut units);
        let mut plan = resolve::resolve(units, tree.clone());
        let is_stuck = |item: &&ItemRename| matches!(item.item, ItemRef::Artist(_)) && !item.conflicts.is_empty();
        let new: Vec<_> = plan.items.iter().filter(is_stuck).cloned().collect();
        if new.is_empty() {
            plan.items.splice(..0, stuck);
            return Ok(plan);
        }
        names.staying.extend(new.iter().filter_map(|item| match item.operations.first() {
            Some(RenameOperation::Move { from, .. }) => Some((item.root_id, from.clone())),
            _ => None,
        }));
        stuck.extend(new);
    }
}
