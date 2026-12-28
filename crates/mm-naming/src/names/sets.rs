use mm_domain::artwork::ArtworkKind;
use mm_domain::profile::{MediaServer, Profile};

use super::Image;
use super::pattern::{expand, word_of};
use crate::sanitize;

/// Folder of a set inside the set info folder of the library.
#[must_use]
pub fn set_folder(set_name: &str) -> String {
    sanitize(set_name)
}

/// Artwork in the folder of a set. Jellyfin and Plex keep it inside the server.
#[must_use]
pub fn set_artwork(profile: &Profile, image: Image) -> Vec<String> {
    let is_known = matches!(
        image.kind,
        ArtworkKind::Poster
            | ArtworkKind::Fanart
            | ArtworkKind::Banner
            | ArtworkKind::Clearlogo
            | ArtworkKind::Clearart
            | ArtworkKind::Disc
            | ArtworkKind::Landscape
    );
    let is_read = profile.servers.iter().any(|server| matches!(server, MediaServer::Kodi | MediaServer::Emby));
    if is_known && is_read { expand([word_of(image.kind).to_owned()], "", image) } else { Vec::new() }
}

/// NFO files in the folder of a set.
#[must_use]
pub fn set_nfo(profile: &Profile) -> Vec<String> {
    let name = |server: &MediaServer| match server {
        MediaServer::Kodi => Some("set.nfo".to_owned()),
        MediaServer::Emby => Some("collection.nfo".to_owned()),
        MediaServer::Jellyfin | MediaServer::Plex => None,
    };
    profile.servers.iter().filter_map(name).collect()
}
