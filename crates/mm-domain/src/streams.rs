//! Technical data of a media file, as `ffprobe` reports it.

use serde::{Deserialize, Serialize};

use crate::release::Resolution;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HdrFormat {
    Hlg,
    Hdr10,
    Hdr10Plus,
    DolbyVision,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoStream {
    pub codec: String,
    pub width: u32,
    pub height: u32,
    /// Display aspect ratio, e.g. 2.39.
    pub aspect_ratio: Option<f32>,
    pub frame_rate: Option<f32>,
    pub bit_depth: Option<u8>,
    /// Bits per second.
    pub bitrate: Option<u64>,
    /// Several at once are common, e.g. Dolby Vision with an HDR10 base layer. Empty for SDR.
    pub hdr: Vec<HdrFormat>,
}

impl VideoStream {
    #[must_use]
    pub fn resolution(&self) -> Resolution {
        Resolution::from_dimensions(self.width, self.height)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioStream {
    pub codec: String,
    /// Codec profile where it matters to the user, e.g. "DTS-HD MA" or "Dolby Atmos".
    pub profile: Option<String>,
    pub channels: u8,
    /// Bits per second.
    pub bitrate: Option<u64>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub default: bool,
}

/// A subtitle track inside the video file. Subtitle files are media files of their own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubtitleStream {
    pub codec: String,
    pub language: Option<String>,
    pub title: Option<String>,
    pub default: bool,
    pub forced: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaInfo {
    pub container: String,
    pub duration_secs: Option<u32>,
    pub video: Option<VideoStream>,
    pub audio: Vec<AudioStream>,
    pub subtitles: Vec<SubtitleStream>,
}
