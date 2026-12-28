//! Rename plans: every file operation a rename will do, in order, with its conflicts.
//!
//! Each item becomes a unit of moves ([`movies`], [`shows`]); [`resolve`] puts the units into an order in which no move
//! hits an existing file, and reports the ones for which there is none.

mod movies;
mod resolve;
mod shows;
mod sidecars;
mod tree;
mod unit;

use std::path::Path;

use mm_domain::ids::RootId;
use mm_domain::movies::Movie;
use mm_domain::profile::RenameTemplates;
use mm_domain::rename::RenamePlan;
use mm_domain::tv::{Episode, Season, Show};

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
