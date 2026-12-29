use mm_domain::artwork::ArtworkKind;
use mm_domain::profile::{MediaServer, Profile};

use super::{Image, clean_extension};

/// Whether a server of the profile reads `album.nfo` and `artist.nfo`. Plex takes everything from the tags.
#[must_use]
pub fn reads_music_nfo(profile: &Profile) -> bool {
    profile.servers.iter().any(|server| *server != MediaServer::Plex)
}

/// The name in the folder of the album. Jellyfin and Emby read more names, but write these.
#[must_use]
pub fn album_artwork(profile: &Profile, image: Image<'_>) -> Option<String> {
    let name = if image.kind == ArtworkKind::Disc { "cdart" } else { stem(image.kind)? };
    named(profile, image, name)
}

/// The name in the folder of the artist.
#[must_use]
pub fn artist_artwork(profile: &Profile, image: Image<'_>) -> Option<String> {
    named(profile, image, stem(image.kind)?)
}

fn stem(kind: ArtworkKind) -> Option<&'static str> {
    match kind {
        ArtworkKind::Poster => Some("folder"),
        ArtworkKind::Fanart => Some("backdrop"),
        ArtworkKind::Clearlogo => Some("logo"),
        _ => None,
    }
}

fn named(profile: &Profile, image: Image<'_>, name: &str) -> Option<String> {
    let is_read = |server: &MediaServer| {
        image.kind == ArtworkKind::Poster || matches!(server, MediaServer::Jellyfin | MediaServer::Emby)
    };
    profile.servers.iter().any(is_read).then(|| format!("{name}.{}", clean_extension(image.extension)))
}
