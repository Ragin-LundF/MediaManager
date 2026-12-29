//! The groups of the settings and what the search finds in them.

use gpui_kit::App;

use super::general::SHORTCUTS;
use super::libraries::DETAILS;
use super::rules::{KINDS, kind_text};
use crate::app::commands::read_only;
use crate::app::i18n::t;

const TEMPLATES: [&str; 9] = [
    "settings.rename_profile",
    "settings.movie_folder",
    "settings.movie_file",
    "settings.show_folder",
    "settings.season_folder",
    "settings.episode_file",
    "settings.artist_folder",
    "settings.album_folder",
    "settings.track_file",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Libraries,
    Servers,
    Sources,
    Connections,
    Artwork,
    Renaming,
    Commands,
    Appearance,
    Shortcuts,
    System,
}

impl Group {
    pub const ALL: [Self; 10] = [
        Self::Libraries,
        Self::Servers,
        Self::Sources,
        Self::Connections,
        Self::Artwork,
        Self::Renaming,
        Self::Commands,
        Self::Appearance,
        Self::Shortcuts,
        Self::System,
    ];

    /// What can be set now. In an offline library only what nobody keeps.
    pub fn all(cx: &App) -> &'static [Self] {
        if read_only(cx).is_some() { &[Self::Appearance, Self::Shortcuts] } else { &Self::ALL }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Libraries => "library",
            Self::Servers => "hard-drive",
            Self::Sources => "globe",
            Self::Connections => "plug",
            Self::Artwork => "image",
            Self::Renaming => "text-cursor-input",
            Self::Commands => "terminal",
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
            Self::Connections => t("settings.connections"),
            Self::Artwork => t("settings.artwork"),
            Self::Renaming => t("settings.renaming"),
            Self::Commands => t("settings.commands"),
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
                plain("settings.kodi_episode_nfos"),
            ]
            .into_iter()
            .chain(KINDS.map(|kind| (kind_text(kind), "settings.words_image")))
            .chain([("settings.actor_images", "settings.words_actors")])
            .collect(),
            Self::Sources => vec![
                ("settings.tmdb_key", "settings.words_key"),
                ("settings.tvdb_key", "settings.words_key"),
                ("settings.fanart_key", "settings.words_key"),
                ("settings.omdb_key", "settings.words_key"),
                plain("settings.tvmaze"),
                ("settings.musicbrainz", "settings.words_music"),
                ("settings.audiodb_key", "settings.words_key"),
                ("settings.discogs_key", "settings.words_key"),
                ("settings.movie_source", "settings.words_order"),
                ("settings.series_source", "settings.words_order"),
                ("settings.music_source", "settings.words_order"),
                ("settings.text_source", "settings.words_order"),
                ("settings.artwork_source", "settings.words_order"),
                ("settings.main_rating", "settings.words_order"),
                plain("settings.metadata_language"),
                plain("settings.fallback_language"),
                ("settings.certification", "settings.words_certification"),
                ("settings.lock_edited", "settings.words_lock"),
                ("settings.trailer_after_match", "settings.words_trailer"),
                ("settings.trailer_quality", "settings.words_trailer"),
                ("settings.subtitle_key", "settings.words_subtitle"),
                ("settings.subtitle_account", "settings.words_subtitle"),
                ("settings.subtitle_languages", "settings.words_subtitle"),
                ("settings.subtitle_quota", "settings.words_subtitle"),
            ],
            Self::Connections => vec![
                ("connect.jellyfin", "connect.words_server"),
                ("connect.emby", "connect.words_server"),
                ("connect.plex", "connect.words_server"),
                ("connect.kodi", "connect.words_server"),
                ("connect.trakt_key", "connect.words_trakt"),
                ("connect.trakt_direction", "connect.words_trakt"),
                ("connect.trakt_sync", "connect.words_trakt"),
            ],
            // The other rows are the images that are switched on; the search leads to the switches.
            Self::Artwork => {
                vec![("settings.max_side", "settings.words_size"), ("settings.to_jpeg", "settings.words_format")]
            }
            Self::Renaming => TEMPLATES
                .map(|key| (key, "settings.words_template"))
                .into_iter()
                .chain([("settings.unwanted_files", "settings.words_unwanted")])
                .collect(),
            Self::Commands => vec![("settings.user_command", "settings.words_command")],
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
                ("settings.ask_before_writing", "settings.words_ask"),
                ("settings.delete_without_trash", "settings.words_delete"),
                ("settings.write_mp3_tags", "settings.words_tags"),
                ("settings.tag_backups", "settings.words_tags"),
                plain("settings.scan_at_start"),
                plain("settings.watch_folders"),
                plain("settings.scan_interval"),
                plain("settings.skipped_folders"),
                plain("settings.bad_words"),
                ("settings.ffprobe", "settings.words_ffprobe"),
                ("settings.ytdlp", "settings.words_trailer"),
                ("settings.offline_folder", "settings.words_offline"),
                ("settings.offline_open", "settings.words_offline"),
                ("settings.backup", "settings.words_backup"),
                ("settings.weekly_backup", "settings.words_backup"),
                ("settings.restore", "settings.words_backup"),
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
