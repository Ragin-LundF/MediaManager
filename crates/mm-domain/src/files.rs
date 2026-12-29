//! Files that belong to a movie, show, season or episode.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::artwork::ArtworkKind;
use crate::ids::{ItemRef, MediaFileId, RootId, Timestamp};
use crate::streams::MediaInfo;

/// What the name of a subtitle file says about it (`Movie.de.forced.srt`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SubtitleTags {
    pub language: Option<String>,
    pub forced: bool,
    /// For the deaf and hard of hearing.
    pub sdh: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    Video,
    Trailer,
    Sample,
    Extra,
    Audio,
    Subtitle(SubtitleTags),
    /// Lyrics beside a track (`.lrc`, `.elrc`, `.txt`).
    Lyrics,
    Nfo,
    Artwork(ArtworkKind),
    /// Theme music or video (`theme.mp3`).
    Theme,
    /// Belongs to the item and moves with it, but has no known meaning.
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaFile {
    pub id: MediaFileId,
    pub root_id: RootId,
    /// Relative to the root.
    pub path: PathBuf,
    pub role: FileRole,
    pub size: u64,
    pub modified: Timestamp,
    /// Number of the part when a video is split (`cd1`, `cd2`).
    pub part: Option<u8>,
    /// What tells several versions of a movie apart, e.g. "1080p" or an edition.
    pub version: Option<String>,
    /// Was there before, but not at the last scan.
    pub missing: bool,
    /// `None` until the file was probed.
    pub info: Option<MediaInfo>,
}

/// Why a video may be damaged. A drive that does not answer says nothing about a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileProblem {
    /// 0 bytes.
    Empty,
    /// `ffprobe` finds nothing in it that it knows.
    Unreadable,
    /// There is sound or text, but no picture.
    NoVideo,
    /// It is much shorter than the known runtime.
    Short,
    /// The file is smaller than it says itself: its end is missing.
    EndsEarly,
}

/// What the library remembers of a file, so that a scan can tell new, changed and vanished files apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownFile {
    pub id: MediaFileId,
    pub root_id: RootId,
    /// Relative to the root.
    pub path: PathBuf,
    pub role: FileRole,
    pub size: u64,
    pub modified: Timestamp,
    pub missing: bool,
    /// Several for a file with several episodes.
    pub owners: Vec<ItemRef>,
}

/// What a mixed library knows of a folder: it is that of a show, or the user said what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownFolder {
    pub root_id: RootId,
    /// Relative to the root.
    pub folder: PathBuf,
    pub is_show: bool,
}
