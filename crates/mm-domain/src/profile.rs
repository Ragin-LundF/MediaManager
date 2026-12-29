//! Profiles: which media servers a library serves and which files are written for them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::artwork::ArtworkKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaServer {
    Plex,
    Emby,
    Jellyfin,
    Kodi,
}

impl MediaServer {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Plex => "Plex",
            Self::Emby => "Emby",
            Self::Jellyfin => "Jellyfin",
            Self::Kodi => "Kodi",
        }
    }
}

/// Rename templates; `mm-naming` defines the placeholders. An empty template leaves that name unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenameTemplates {
    pub movie_folder: String,
    pub movie_file: String,
    pub show_folder: String,
    pub season_folder: String,
    pub episode_file: String,
    pub artist_folder: String,
    /// One folder in that of the artist, or in the one the album lies in now.
    pub album_folder: String,
    pub track_file: String,
    /// Names of files that a rename moves to the Trash; `*` and `?` stand for any characters.
    pub unwanted_files: Vec<String>,
}

impl Default for RenameTemplates {
    /// `${parent}` keeps folders like `Kids` that group movies or shows.
    fn default() -> Self {
        Self {
            movie_folder: "${parent}/${title}${ - ,edition,} (${year})".to_owned(),
            movie_file: "${title}${ - ,edition,} (${year}) ${videoFormat} ${audioCodec}".to_owned(),
            show_folder: "${parent}/${showTitle} (${showYear})".to_owned(),
            season_folder: "Season ${seasonNr2}".to_owned(),
            episode_file: "${showTitle} - S${seasonNr2}E${episodeNr2} - ${title}".to_owned(),
            artist_folder: "${parent}/${albumArtist}".to_owned(),
            album_folder: "${album} (${year})".to_owned(),
            track_file: "${,discNr,-}${trackNr2} - ${title}".to_owned(),
            unwanted_files: Vec::new(),
        }
    }
}

/// Templates with a name, for the libraries that chose them instead of those in their [`Profile`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RenameProfile {
    pub id: u32,
    pub name: String,
    pub templates: RenameTemplates,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(clippy::struct_excessive_bools, reason = "each stands for itself")]
pub struct Profile {
    pub servers: BTreeSet<MediaServer>,
    pub write_nfo: bool,
    /// Kodi 22 reads an own NFO for each episode of a video with several. The common one is written in any case.
    pub kodi_episode_nfos: bool,
    pub artwork: BTreeSet<ArtworkKind>,
    /// File names without extension that replace the ones `mm-naming` picks for the servers. `<base>` stands for the
    /// name of the video.
    pub artwork_names: BTreeMap<ArtworkKind, Vec<String>>,
    /// How many extra backgrounds a title gets when they are in `artwork`.
    pub extra_fanart_count: u8,
    /// Narrower images are no extra background, unless the user picks them.
    pub extra_fanart_min_width: u32,
    /// Images whose longer side has more pixels are made smaller before they are saved.
    pub max_image_side: Option<u32>,
    /// Saves PNG and WebP images as JPEG, except see-through ones.
    pub converts_to_jpeg: bool,
    /// Also images of actors, for servers that look for them next to the videos.
    pub actor_images: bool,
    pub templates: RenameTemplates,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            servers: [MediaServer::Plex, MediaServer::Emby, MediaServer::Jellyfin].into(),
            write_nfo: true,
            kodi_episode_nfos: false,
            artwork: [
                ArtworkKind::Poster,
                ArtworkKind::Fanart,
                ArtworkKind::Banner,
                ArtworkKind::Landscape,
                ArtworkKind::Clearlogo,
                ArtworkKind::Thumb,
            ]
            .into(),
            artwork_names: BTreeMap::new(),
            extra_fanart_count: 5,
            extra_fanart_min_width: 1280,
            max_image_side: None,
            converts_to_jpeg: false,
            actor_images: false,
            templates: RenameTemplates::default(),
        }
    }
}
