use mm_domain::artwork::ArtworkKind;
use mm_domain::profile::{MediaServer, Profile};
use mm_domain::tv::EpisodeNumber;

use super::pattern::{BASE, expand, own_patterns, word_of};
use super::{Image, clean_extension};

/// Artwork of a show in its folder.
#[must_use]
pub fn show_artwork(profile: &Profile, image: Image) -> Vec<String> {
    let mut own = own_patterns(profile, image.kind);
    own.retain(|pattern| !pattern.contains(BASE));
    if !own.is_empty() {
        return expand(own, "", image);
    }
    let pattern = |server: &MediaServer| match (image.kind, server) {
        (ArtworkKind::Squareart, MediaServer::Plex) => Some("square"),
        (ArtworkKind::Thumb | ArtworkKind::Squareart, _) | (ArtworkKind::Extrafanart, MediaServer::Plex) => None,
        (ArtworkKind::Extrafanart, MediaServer::Jellyfin) => Some("backdrop#"),
        (ArtworkKind::Extrafanart, _) => Some("extrafanart/fanart#"),
        (kind, _) => Some(word_of(kind)),
    };
    expand(profile.servers.iter().filter_map(pattern).map(str::to_owned), "", image)
}

/// Artwork of a season, relative to the show folder. `season_folder` is `None` when the episodes lie directly in the
/// show folder. Names the user set for a kind are for movies and shows only.
#[must_use]
pub fn season_artwork(profile: &Profile, season: u32, season_folder: Option<&str>, image: Image) -> Vec<String> {
    let word = match image.kind {
        ArtworkKind::Poster | ArtworkKind::Fanart | ArtworkKind::Banner | ArtworkKind::Landscape => word_of(image.kind),
        _ => return Vec::new(),
    };
    let prefix = if season == 0 { "season-specials".to_owned() } else { format!("season{season:02}") };
    let in_show_folder = format!("{prefix}-{word}");
    let pattern = |server: &MediaServer| match (server, season_folder) {
        (MediaServer::Plex, _) if image.kind != ArtworkKind::Poster => None,
        (MediaServer::Kodi | MediaServer::Emby, _) | (_, None) => Some(in_show_folder.clone()),
        (MediaServer::Jellyfin, Some(folder)) => {
            let word = if image.kind == ArtworkKind::Fanart { "backdrop" } else { word };
            Some(format!("{folder}/{word}"))
        }
        (MediaServer::Plex, Some(folder)) if season == 0 => Some(format!("{folder}/season-specials-poster")),
        (MediaServer::Plex, Some(folder)) => Some(format!("{folder}/Season{season:02}")),
    };
    expand(profile.servers.iter().filter_map(pattern), "", image)
}

/// Artwork of an episode, next to its video. `base` is the name from [`super::video_bases`].
#[must_use]
pub fn episode_artwork(profile: &Profile, base: &str, image: Image) -> Vec<String> {
    if image.kind != ArtworkKind::Thumb {
        return Vec::new();
    }
    let mut own = own_patterns(profile, image.kind);
    own.retain(|pattern| pattern.contains(BASE));
    if !own.is_empty() {
        return expand(own, base, image);
    }
    let pattern = |server: &MediaServer| if *server == MediaServer::Plex { BASE } else { "<base>-thumb" };
    expand(profile.servers.iter().map(pattern).map(str::to_owned), base, image)
}

#[must_use]
pub fn show_nfo() -> &'static str {
    "tvshow.nfo"
}

/// NFO of a season, relative to the show folder. Only Jellyfin and Emby read it, and only in a season folder.
#[must_use]
pub fn season_nfo(profile: &Profile, season_folder: Option<&str>) -> Option<String> {
    let is_read = profile.servers.iter().any(|server| matches!(server, MediaServer::Jellyfin | MediaServer::Emby));
    season_folder.filter(|_| is_read).map(|folder| format!("{folder}/season.nfo"))
}

/// NFO next to the video, also when the video holds several episodes.
#[must_use]
pub fn episode_nfo(base: &str) -> String {
    format!("{base}.nfo")
}

/// What Kodi 22 looks for before [`episode_nfo`], when a video holds several episodes. `None` when the profile does not
/// want it.
#[must_use]
pub fn kodi_episode_nfo(profile: &Profile, base: &str, number: EpisodeNumber) -> Option<String> {
    let is_wanted = profile.kodi_episode_nfos && profile.servers.contains(&MediaServer::Kodi);
    is_wanted.then(|| format!("{base}-S{:02}E{:02}.nfo", number.season, number.episode))
}

/// The episode that a file with a name of [`kodi_episode_nfo`] is about.
#[must_use]
pub fn number_of_kodi_nfo(base: &str, name: &str) -> Option<EpisodeNumber> {
    let name = name.to_lowercase();
    let number = name.strip_prefix(&base.to_lowercase())?.strip_prefix("-s")?.strip_suffix(".nfo")?;
    let (season, episode) = number.split_once('e')?;
    Some(EpisodeNumber { season: season.parse().ok()?, episode: episode.parse().ok()? })
}

#[must_use]
pub fn show_trailer(extension: &str) -> String {
    format!("tvshow-trailer.{}", clean_extension(extension))
}
