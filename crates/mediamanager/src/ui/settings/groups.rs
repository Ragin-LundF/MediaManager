//! The groups of the settings and what the search finds in them.

use super::general::SHORTCUTS;
use super::libraries::DETAILS;
use super::rules::{KINDS, kind_text};
use crate::app::i18n::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Libraries,
    Servers,
    Sources,
    Artwork,
    Renaming,
    Appearance,
    Shortcuts,
    System,
}

impl Group {
    pub const ALL: [Self; 8] = [
        Self::Libraries,
        Self::Servers,
        Self::Sources,
        Self::Artwork,
        Self::Renaming,
        Self::Appearance,
        Self::Shortcuts,
        Self::System,
    ];

    pub fn icon(self) -> &'static str {
        match self {
            Self::Libraries => "library",
            Self::Servers => "hard-drive",
            Self::Sources => "globe",
            Self::Artwork => "image",
            Self::Renaming => "text-cursor-input",
            Self::Appearance => "palette",
            Self::Shortcuts => "keyboard",
            Self::System => "settings",
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::Libraries => t("settings.libraries"),
            Self::Servers => t("settings.servers"),
            Self::Sources => t("settings.sources"),
            Self::Artwork => t("settings.artwork"),
            Self::Renaming => t("settings.renaming"),
            Self::Appearance => t("settings.appearance"),
            Self::Shortcuts => t("settings.shortcuts"),
            Self::System => t("settings.system"),
        }
    }

    /// The text keys of its rows, each with a text of other words to find it by.
    pub fn rows(self) -> Vec<(&'static str, &'static str)> {
        let plain = |key| (key, "");
        match self {
            Self::Libraries => DETAILS.map(|key| (key, "settings.words_library")).into(),
            Self::Servers => [
                ("settings.scope", "settings.words_scope"),
                ("settings.plex", "settings.words_server"),
                ("settings.emby", "settings.words_server"),
                ("settings.jellyfin", "settings.words_server"),
                ("settings.kodi", "settings.words_server"),
                plain("settings.nfo_files"),
            ]
            .into_iter()
            .chain(KINDS.map(|kind| (kind_text(kind), "settings.words_image")))
            .collect(),
            Self::Sources => vec![
                ("settings.tmdb_key", "settings.words_key"),
                plain("settings.tvmaze"),
                plain("settings.series_source"),
                plain("settings.metadata_language"),
                plain("settings.fallback_language"),
                ("settings.certification", "settings.words_certification"),
                ("settings.lock_edited", "settings.words_lock"),
            ],
            // Its rows are the images that are switched on; the search leads to the switches.
            Self::Artwork => Vec::new(),
            Self::Renaming => [
                "settings.movie_folder",
                "settings.movie_file",
                "settings.show_folder",
                "settings.season_folder",
                "settings.episode_file",
            ]
            .map(|key| (key, "settings.words_template"))
            .into(),
            Self::Appearance => vec![
                plain("settings.language"),
                ("settings.mode", "settings.words_mode"),
                ("settings.theme", "settings.words_theme"),
                plain("settings.spines"),
                ("settings.text_size", "settings.words_text_size"),
                plain("settings.animations"),
            ],
            Self::Shortcuts => SHORTCUTS.map(|(key, _)| (key, "settings.words_shortcut")).into(),
            Self::System => vec![
                plain("settings.scan_at_start"),
                plain("settings.watch_folders"),
                plain("settings.scan_interval"),
                plain("settings.skipped_folders"),
                plain("settings.bad_words"),
                ("settings.ffprobe", "settings.words_ffprobe"),
                plain("settings.deleted_files"),
                ("settings.log", "settings.words_log"),
                plain("settings.version"),
            ],
        }
    }
}

/// Where a search leads: a group, or one of its rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub group: Group,
    pub row: Option<&'static str>,
}

/// Settings with all words of `query` in their title, their other words or their group. Hits in the title come first.
pub fn search(query: &str) -> Vec<Hit> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut hits: Vec<(bool, Hit)> = Vec::new();
    for group in Group::ALL {
        let name = group.text().to_lowercase();
        let has_all = |text: &str| words.iter().all(|word| text.contains(word.as_str()));
        if has_all(&name) {
            hits.push((true, Hit { group, row: None }));
        }
        for (row, others) in group.rows() {
            let title = t(row).to_lowercase();
            let others = if others.is_empty() { String::new() } else { t(others).to_lowercase() };
            if has_all(&format!("{title} {others} {name}")) {
                hits.push((has_all(&title), Hit { group, row: Some(row) }));
            }
        }
    }
    hits.sort_by_key(|(in_title, _)| !in_title);
    hits.into_iter().map(|(_, hit)| hit).collect()
}
