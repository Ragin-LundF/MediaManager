//! Libraries: named collections of movies, TV shows or music with their root folders.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ids::{LibraryId, RootId};
use crate::profile::{Profile, RenameTemplates};
use crate::settings::Settings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryKind {
    Movies,
    Tv,
    /// Movies and series. Each title knows by itself which it is.
    Mixed,
    /// Never mixed with movies or series.
    Music,
}

impl LibraryKind {
    #[must_use]
    pub fn has_movies(self) -> bool {
        matches!(self, Self::Movies | Self::Mixed)
    }

    #[must_use]
    pub fn has_shows(self) -> bool {
        matches!(self, Self::Tv | Self::Mixed)
    }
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
    /// Which of [`Settings::rename_profiles`] names the files. `None` takes the templates of the profile.
    pub rename_profile: Option<u32>,
}

impl Library {
    #[must_use]
    pub fn effective_profile<'a>(&'a self, default: &'a Profile) -> &'a Profile {
        self.profile.as_ref().unwrap_or(default)
    }

    /// One that was deleted counts as none.
    #[must_use]
    pub fn rename_templates<'a>(&'a self, settings: &'a Settings) -> &'a RenameTemplates {
        let named = settings.rename_profiles.iter().find(|named| Some(named.id) == self.rename_profile);
        named.map_or(&self.effective_profile(&settings.default_profile).templates, |named| &named.templates)
    }
}
