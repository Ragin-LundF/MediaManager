//! Settings of the app. API keys are not here: they are in a file of their own.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::commands::UserCommand;
use crate::metadata::Provider;
use crate::profile::{MediaServer, Profile, RenameProfile};
use crate::servers::{ServerConnection, SyncDirection};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiLanguage {
    #[default]
    System,
    English,
    German,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub language: UiLanguage,
    pub color_mode: ColorMode,
    /// Name of a UI theme; the UI falls back to its default for an unknown one.
    pub theme: String,
    /// Text size in percent of the normal one.
    pub text_scale: u8,
    /// Off shows every movement at its end, whatever the system setting is.
    pub animations: bool,
    /// Text on spines reads from bottom to top, as on German books.
    pub spines_read_up: bool,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            language: UiLanguage::default(),
            color_mode: ColorMode::default(),
            theme: "default".to_owned(),
            text_scale: 100,
            animations: true,
            spines_read_up: false,
        }
    }
}

/// How often all libraries are scanned, whatever else happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanInterval {
    #[default]
    Off,
    Hourly,
    SixHours,
    Daily,
}

impl ScanInterval {
    #[must_use]
    pub fn duration(self) -> Option<Duration> {
        match self {
            Self::Off => None,
            Self::Hourly => Some(Duration::from_hours(1)),
            Self::SixHours => Some(Duration::from_hours(6)),
            Self::Daily => Some(Duration::from_hours(24)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScanSettings {
    /// Looks for changes in all libraries when the app starts.
    pub at_start: bool,
    /// Scans a library when something in its folders changes.
    pub watch_folders: bool,
    pub interval: ScanInterval,
    /// Folder names that are never scanned, besides the built-in ones.
    pub skipped_folders: Vec<String>,
    /// Words that are never part of a title.
    pub bad_words: Vec<String>,
    /// `None` looks for `ffprobe` on the search path.
    pub ffprobe_path: Option<PathBuf>,
}

impl Default for ScanSettings {
    fn default() -> Self {
        Self {
            at_start: true,
            watch_folders: true,
            interval: ScanInterval::default(),
            skipped_folders: Vec::new(),
            bad_words: Vec::new(),
            ffprobe_path: None,
        }
    }
}

/// Provider lists are in order of preference: the first one that can be used is the main source, the others fill what it
/// left empty. The metadata language belongs to each library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScrapeSettings {
    pub movie_providers: Vec<Provider>,
    pub tv_providers: Vec<Provider>,
    /// `MusicBrainz` alone tells which album or artist it is, wherever it stands; the order says who fills the fields.
    pub music_providers: Vec<Provider>,
    /// The metadata sources help out after these.
    pub artwork_providers: Vec<Provider>,
    /// Titles and plots come from here where it has them; `None` for the main source.
    pub text_provider: Option<Provider>,
    /// This rating comes first, which makes it the main one; `None` keeps the order of the sources.
    pub main_rating: Option<Provider>,
    /// Used where a provider has no text in the language of the library.
    pub fallback_language: String,
    pub certification_country: String,
}

impl Default for ScrapeSettings {
    fn default() -> Self {
        Self {
            movie_providers: vec![Provider::Tmdb],
            // TMDB is used once it has a key; TVmaze needs none.
            tv_providers: vec![Provider::Tmdb, Provider::Tvmaze],
            music_providers: vec![Provider::MusicBrainz, Provider::TheAudioDb, Provider::Discogs],
            artwork_providers: vec![Provider::Tmdb, Provider::FanartTv],
            text_provider: None,
            main_rating: None,
            fallback_language: "en".to_owned(),
            certification_country: "DE".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrailerSettings {
    /// `None` looks for `yt-dlp` on the search path.
    pub ytdlp_path: Option<PathBuf>,
    /// Gets the missing trailer of each title after its match.
    pub after_match: bool,
    /// Lines of the picture; a trailer that only exists larger is taken nevertheless.
    pub max_height: u16,
}

impl Default for TrailerSettings {
    fn default() -> Self {
        Self { ytdlp_path: None, after_match: false, max_height: 1080 }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleSettings {
    /// Codes of two letters. Empty stands for the metadata language of the library.
    pub languages: Vec<String>,
}

/// A copy of the library that can be read without this computer or its drives.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OfflineSettings {
    /// Where the copy is kept up to date. `None` when there is none.
    pub folder: Option<PathBuf>,
    /// The copy that was looked at last, to offer it again.
    pub last_opened: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(clippy::struct_excessive_bools, reason = "switches of the user that have nothing to do with each other")]
pub struct Settings {
    /// Editing a field by hand protects it from later scrapes.
    pub lock_edited_fields: bool,
    /// Shows what would happen to files in media folders before it happens.
    pub ask_before_writing: bool,
    /// Replaced and removed files are deleted for good on a network drive that has neither a trash nor a recycle bin.
    /// Otherwise they stay, and the change fails.
    pub delete_without_trash: bool,
    /// Without it nothing in the app writes into audio files.
    pub write_mp3_tags: bool,
    /// The app copies its own data once a week.
    pub weekly_backup: bool,
    pub appearance: AppearanceSettings,
    pub default_profile: Profile,
    /// Libraries can choose one of them for the names of their files.
    pub rename_profiles: Vec<RenameProfile>,
    pub scan: ScanSettings,
    pub scrape: ScrapeSettings,
    pub trailers: TrailerSettings,
    pub subtitles: SubtitleSettings,
    /// Servers that are told about changed files.
    pub servers: BTreeMap<MediaServer, ServerConnection>,
    pub trakt_direction: SyncDirection,
    /// Programs the user can run on titles.
    pub commands: Vec<UserCommand>,
    pub offline: OfflineSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lock_edited_fields: true,
            ask_before_writing: true,
            delete_without_trash: false,
            write_mp3_tags: false,
            weekly_backup: true,
            appearance: AppearanceSettings::default(),
            default_profile: Profile::default(),
            rename_profiles: Vec::new(),
            scan: ScanSettings::default(),
            scrape: ScrapeSettings::default(),
            trailers: TrailerSettings::default(),
            subtitles: SubtitleSettings::default(),
            servers: BTreeMap::new(),
            trakt_direction: SyncDirection::default(),
            commands: Vec::new(),
            offline: OfflineSettings::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artwork::ArtworkKind;

    #[test]
    fn settings_of_another_version_still_load() {
        let settings: Settings = serde_json::from_str(
            r#"{"appearance":{"color_mode":"dark"},"scan":{"at_start":false,"removed_option":true}}"#,
        )
        .unwrap();
        let expected = Settings {
            appearance: AppearanceSettings { color_mode: ColorMode::Dark, ..Default::default() },
            scan: ScanSettings {
                at_start: false,
                watch_folders: true,
                interval: ScanInterval::Off,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(settings, expected);
    }

    /// Maps with enums as keys are the part of the settings most likely to break in JSON.
    #[test]
    fn a_changed_profile_survives_a_round_trip() {
        let mut settings = Settings::default();
        settings.servers.insert(MediaServer::Plex, ServerConnection::default());
        settings.default_profile.artwork_names.insert(ArtworkKind::Poster, vec!["folder".to_owned()]);
        let json = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), settings);
    }
}
