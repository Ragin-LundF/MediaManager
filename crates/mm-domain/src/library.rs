//! Libraries: named collections of movies or TV shows with their root folders.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ids::{LibraryId, RootId};
use crate::profile::Profile;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryKind {
    Movies,
    Tv,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoot {
    pub id: RootId,
    /// Absolute path of the folder.
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Library {
    pub id: LibraryId,
    pub name: String,
    pub kind: LibraryKind,
    /// Name of a colour in the UI palette.
    pub color: String,
    /// Name of an icon in the UI icon set.
    pub icon: String,
    pub roots: Vec<LibraryRoot>,
    pub metadata_language: String,
    /// Absolute path of the folder for artwork and NFO files of movie sets. `None` writes no such files.
    pub set_info_folder: Option<PathBuf>,
    /// Replaces the default profile of the settings as a whole.
    pub profile: Option<Profile>,
}

impl Library {
    #[must_use]
    pub fn effective_profile<'a>(&'a self, default: &'a Profile) -> &'a Profile {
        self.profile.as_ref().unwrap_or(default)
    }
}
