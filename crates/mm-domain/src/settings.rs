//! Settings of the app. API keys are not here: they live in the OS keychain.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::metadata::Provider;
use crate::profile::Profile;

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

/// Provider lists are in order of preference. The metadata language belongs to each library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScrapeSettings {
    pub movie_providers: Vec<Provider>,
    pub tv_providers: Vec<Provider>,
    pub artwork_providers: Vec<Provider>,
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
            artwork_providers: vec![Provider::Tmdb, Provider::FanartTv],
            fallback_language: "en".to_owned(),
            certification_country: "DE".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Editing a field by hand protects it from later scrapes.
    pub lock_edited_fields: bool,
    pub appearance: AppearanceSettings,
    pub default_profile: Profile,
    pub scan: ScanSettings,
    pub scrape: ScrapeSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lock_edited_fields: true,
            appearance: AppearanceSettings::default(),
            default_profile: Profile::default(),
            scan: ScanSettings::default(),
            scrape: ScrapeSettings::default(),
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

    /// The map with artwork kinds as keys is the part of the settings most likely to break in JSON.
    #[test]
    fn a_changed_profile_survives_a_round_trip() {
        let mut settings = Settings::default();
        settings.default_profile.artwork_names.insert(ArtworkKind::Poster, vec!["folder".to_owned()]);
        let json = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), settings);
    }
}
