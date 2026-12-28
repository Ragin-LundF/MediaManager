use mm_domain::artwork::ArtworkKind;
use mm_domain::files::{FileRole, MediaFile};
use mm_domain::movies::{Movie, MovieLayout};
use mm_domain::profile::{MediaServer, Profile};

use super::pattern::{BASE, expand, own_patterns, without_base, word_of};
use super::{Image, clean_extension, versions, video_bases};
use crate::discs::home_of_loose;

/// What decides the names of a movie's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoviePlace {
    pub layout: MovieLayout,
    /// See [`video_bases`]; ignored for disc folders.
    pub bases: Vec<String>,
}

impl MoviePlace {
    #[must_use]
    pub fn of(movie: &Movie) -> Self {
        let mut videos = movie.files.iter().filter(|file| file.role == FileRole::Video);
        let has_loose_disc = videos.any(|video| home_of_loose(&video.path).is_some());
        // A loose disc needs the names of a disc, but has no disc folder to put an NFO into: like a HD DVD.
        let layout = if has_loose_disc { MovieLayout::HdDvdFolder } else { movie.layout };
        let present: Vec<&MediaFile> =
            movie.files.iter().filter(|file| file.role == FileRole::Video && !file.missing).collect();
        // A version in another folder has no use for files here.
        let here: Vec<MediaFile> = versions(&present)
            .into_iter()
            .filter(|parts| parts.iter().any(|part| movie.is_home(&part.path)))
            .flatten()
            .cloned()
            .collect();
        Self { layout, bases: video_bases(if here.is_empty() { &movie.files } else { &here }) }
    }

    /// Versions share their artwork, and a disc has no video name: both use names like `poster.jpg`.
    fn needs_short_names(&self) -> bool {
        match self.layout {
            MovieLayout::OwnFolder => self.bases.len() > 1,
            MovieLayout::SharedFolder => false,
            MovieLayout::DvdFolder | MovieLayout::BlurayFolder | MovieLayout::HdDvdFolder => true,
        }
    }
}

/// Where to store an image, e.g. `Heat (1995)-poster.jpg` and `poster.jpg`. Empty when no server of the profile reads
/// this kind.
#[must_use]
pub fn movie_artwork(profile: &Profile, place: &MoviePlace, image: Image) -> Vec<String> {
    let own = own_patterns(profile, image.kind);
    let patterns: Vec<String> = if own.is_empty() {
        profile.servers.iter().filter_map(|server| pattern(image.kind, *server)).map(str::to_owned).collect()
    } else {
        own
    };
    if place.needs_short_names() {
        let patterns = patterns.iter().map(|pattern| without_base(pattern)).filter(|pattern| !pattern.is_empty());
        return expand(patterns, "", image);
    }
    if place.layout == MovieLayout::OwnFolder {
        return place.bases.first().map_or_default(|base| expand(patterns, base, image));
    }
    if image.kind == ArtworkKind::Extrafanart {
        return Vec::new();
    }
    let patterns = patterns
        .into_iter()
        .map(|pattern| if pattern.contains(BASE) { pattern } else { format!("{BASE}-{}", word_of(image.kind)) });
    let patterns: Vec<String> = patterns.collect();
    let mut names: Vec<String> = place.bases.iter().flat_map(|base| expand(patterns.clone(), base, image)).collect();
    names.dedup();
    names
}

/// Names of the NFO file.
#[must_use]
pub fn movie_nfo(profile: &Profile, place: &MoviePlace) -> Vec<String> {
    let for_kodi = match place.layout {
        MovieLayout::OwnFolder | MovieLayout::SharedFolder => {
            return place.bases.iter().map(|base| format!("{base}.nfo")).collect();
        }
        MovieLayout::DvdFolder => Some("VIDEO_TS/VIDEO_TS.nfo"),
        MovieLayout::BlurayFolder => Some("BDMV/index.nfo"),
        MovieLayout::HdDvdFolder => None,
    };
    let for_kodi = for_kodi.filter(|_| profile.servers.contains(&MediaServer::Kodi));
    ["movie.nfo"].into_iter().chain(for_kodi).map(str::to_owned).collect()
}

/// Name of the trailer; `None` for a movie without video.
#[must_use]
pub fn movie_trailer(place: &MoviePlace, extension: &str) -> Option<String> {
    let base = match place.layout {
        MovieLayout::OwnFolder | MovieLayout::SharedFolder => place.bases.first()?,
        MovieLayout::DvdFolder | MovieLayout::BlurayFolder | MovieLayout::HdDvdFolder => "movie",
    };
    Some(format!("{base}-trailer.{}", clean_extension(extension)))
}

/// The name a server reads in a folder with one movie.
fn pattern(kind: ArtworkKind, server: MediaServer) -> Option<&'static str> {
    use MediaServer::{Emby, Jellyfin, Kodi, Plex};
    Some(match (kind, server) {
        (ArtworkKind::Poster, Plex) => "poster",
        (ArtworkKind::Poster, _) => "<base>-poster",
        (ArtworkKind::Fanart, Plex | Emby) => "fanart",
        (ArtworkKind::Fanart, _) => "<base>-fanart",
        (ArtworkKind::Clearlogo, Plex) => "clearlogo",
        (ArtworkKind::Clearlogo, _) => "<base>-clearlogo",
        (ArtworkKind::Squareart, Plex) => "square",
        (ArtworkKind::Banner, Kodi | Jellyfin | Emby) => "<base>-banner",
        (ArtworkKind::Landscape, Kodi | Jellyfin | Emby) => "<base>-landscape",
        (ArtworkKind::Clearart, Kodi | Emby) => "<base>-clearart",
        (ArtworkKind::Disc, Kodi | Emby) => "<base>-disc",
        (ArtworkKind::Keyart, Kodi) => "<base>-keyart",
        (ArtworkKind::Extrafanart, Kodi | Emby) => "extrafanart/fanart#",
        (ArtworkKind::Extrafanart, Jellyfin) => "backdrop#",
        _ => return None,
    })
}
