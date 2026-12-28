//! Names of technical things. They are the same in every language.

use mm_domain::release::{MediaSource, Resolution};
use mm_domain::streams::{AudioStream, HdrFormat};

pub fn resolution_text(resolution: Resolution) -> &'static str {
    match resolution {
        Resolution::Sd => "SD",
        Resolution::P576 => "576p",
        Resolution::P720 => "720p",
        Resolution::P1080 => "1080p",
        Resolution::P1440 => "1440p",
        Resolution::P2160 => "2160p",
        Resolution::P4320 => "4320p",
    }
}

pub fn hdr_text(format: HdrFormat) -> &'static str {
    match format {
        HdrFormat::Hlg => "HLG",
        HdrFormat::Hdr10 => "HDR10",
        HdrFormat::Hdr10Plus => "HDR10+",
        HdrFormat::DolbyVision => "Dolby Vision",
    }
}

pub const SOURCES: [MediaSource; 17] = [
    MediaSource::UhdBluray,
    MediaSource::Bluray,
    MediaSource::HdDvd,
    MediaSource::Dvd,
    MediaSource::DvdScreener,
    MediaSource::WebDl,
    MediaSource::WebRip,
    MediaSource::Stream,
    MediaSource::HdRip,
    MediaSource::Tv,
    MediaSource::DVhs,
    MediaSource::Vhs,
    MediaSource::LaserDisc,
    MediaSource::R5,
    MediaSource::Telecine,
    MediaSource::Telesync,
    MediaSource::Cam,
];

pub fn source_text(source: MediaSource) -> &'static str {
    match source {
        MediaSource::UhdBluray => "UHD Blu-ray",
        MediaSource::Bluray => "Blu-ray",
        MediaSource::HdDvd => "HD DVD",
        MediaSource::Dvd => "DVD",
        MediaSource::DvdScreener => "DVD Screener",
        MediaSource::WebDl => "WEB-DL",
        MediaSource::WebRip => "WEBRip",
        MediaSource::Stream => "Stream",
        MediaSource::HdRip => "HDRip",
        MediaSource::Tv => "TV",
        MediaSource::DVhs => "D-VHS",
        MediaSource::Vhs => "VHS",
        MediaSource::LaserDisc => "LaserDisc",
        MediaSource::R5 => "R5",
        MediaSource::Telecine => "Telecine",
        MediaSource::Telesync => "Telesync",
        MediaSource::Cam => "Cam",
    }
}

/// `ffprobe` names: "hevc" is H.265 on every box.
pub fn codec_text(codec: &str) -> String {
    match codec.to_lowercase().as_str() {
        "h264" | "avc" | "x264" => "H.264".to_owned(),
        "hevc" | "h265" | "x265" => "H.265".to_owned(),
        "mpeg2video" => "MPEG-2".to_owned(),
        "mpeg4" => "MPEG-4".to_owned(),
        other => other.to_uppercase(),
    }
}

/// "DTS-HD MA 5.1"
pub fn audio_text(stream: &AudioStream) -> String {
    let codec = stream.profile.clone().unwrap_or_else(|| stream.codec.to_uppercase());
    let channels = match stream.channels {
        0 => return codec,
        6 => "5.1".to_owned(),
        7 => "6.1".to_owned(),
        8 => "7.1".to_owned(),
        count => format!("{count}.0"),
    };
    format!("{codec} {channels}")
}

/// "DE, EN": every language once, `None` when none is known.
pub fn languages_text<'a>(codes: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut known: Vec<String> = Vec::new();
    for code in codes {
        let code = mm_domain::languages::to_two_letters(code).to_uppercase();
        if !known.contains(&code) {
            known.push(code);
        }
    }
    (!known.is_empty()).then(|| known.join(", "))
}
