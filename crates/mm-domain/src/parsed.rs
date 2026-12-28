//! What a file or folder name says about its content.

use time::Date;

use crate::metadata::ExternalId;
use crate::release::{Edition, MediaSource, Resolution};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedName {
    pub title: String,
    pub year: Option<u16>,
    /// 0 for specials.
    pub season: Option<u32>,
    /// Several for a file with several episodes.
    pub episodes: Vec<u32>,
    /// Absolute numbers, when the name has no season.
    pub absolute_episodes: Vec<u32>,
    /// For shows named by date (`Show.2026-12-28`).
    pub air_date: Option<Date>,
    pub episode_title: Option<String>,
    pub edition: Option<Edition>,
    pub source: Option<MediaSource>,
    pub resolution: Option<Resolution>,
    pub languages: Vec<String>,
    /// The original audio track is included too (`German.DL`).
    pub dual_language: bool,
    /// Number of the part when a video is split (`cd1`).
    pub part: Option<u8>,
    /// Label after the title and year that tells versions apart (`Heat (1995) - 1080p`).
    pub version: Option<String>,
    /// Ids in the name, e.g. `{tmdb-603}` or `[imdbid-tt0133093]`.
    pub ids: Vec<ExternalId>,
}
