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

/// Rename templates; `mm-naming` defines the placeholders. An empty template leaves that name unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenameTemplates {
    pub movie_folder: String,
    pub movie_file: String,
    pub show_folder: String,
    pub season_folder: String,
    pub episode_file: String,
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
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub servers: BTreeSet<MediaServer>,
    pub write_nfo: bool,
    pub artwork: BTreeSet<ArtworkKind>,
    /// File names without extension that replace the ones `mm-naming` picks for the servers. `<base>` stands for the
    /// name of the video.
    pub artwork_names: BTreeMap<ArtworkKind, Vec<String>>,
    pub templates: RenameTemplates,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            servers: [MediaServer::Plex, MediaServer::Emby, MediaServer::Jellyfin].into(),
            write_nfo: true,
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
            templates: RenameTemplates::default(),
        }
    }
}
