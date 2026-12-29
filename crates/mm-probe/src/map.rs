//! The JSON of ffprobe to the domain types. Read as plain values: a missing or odd field costs only that field.

use std::path::Path;

use mm_domain::languages::to_two_letters;
use mm_domain::streams::{AudioStream, HdrFormat, MediaInfo, SubtitleStream, VideoStream};
use serde_json::Value;

use crate::ProbeError;

pub struct Probed {
    pub info: MediaInfo,
    /// Stream index of `info.video`, for a second look into its frames.
    pub video_index: u64,
}

pub fn media_info(json: &[u8], file: &Path) -> Result<Probed, ProbeError> {
    let root: Value = serde_json::from_slice(json).map_err(|_| ProbeError::InvalidOutput)?;
    let streams = root["streams"].as_array().ok_or(ProbeError::InvalidOutput)?;
    let format = &root["format"];
    let of_type = |kind: &'static str| streams.iter().filter(move |stream| stream["codec_type"] == kind);
    // Cover art is a video stream too.
    let video = of_type("video").find(|stream| !flag(stream, "attached_pic"));

    let container = file
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .or_else(|| text(&format["format_name"]).and_then(|names| names.split(',').next().map(str::to_owned)));
    let duration = positive(&format["duration"]).or_else(|| video.and_then(|video| positive(&video["duration"])));
    let info = MediaInfo {
        container: container.unwrap_or_default(),
        // Saturating float cast.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        duration_secs: duration.map(|seconds| seconds.round() as u32),
        video: video.map(video_stream),
        audio: of_type("audio").map(audio_stream).collect(),
        subtitles: of_type("subtitle").map(subtitle_stream).collect(),
    };
    Ok(Probed { info, video_index: video.and_then(|video| integer(&video["index"])).unwrap_or(0) })
}

/// `AVERROR_INVALIDDATA`: the only error that is about the content. A drive that does not answer, a file that is gone
/// and a missing permission have other codes.
const INVALID_DATA: i64 = -1_094_995_529;

/// Whether `ffprobe` gave up because of what is in the file.
pub fn is_invalid_data(json: &[u8]) -> bool {
    let root: Value = serde_json::from_slice(json).unwrap_or_default();
    root["error"]["code"].as_i64() == Some(INVALID_DATA)
}

/// Whether the frame answer carries the SMPTE 2094-40 metadata.
pub fn has_hdr10_plus(json: &[u8]) -> bool {
    let root: Value = serde_json::from_slice(json).unwrap_or_default();
    let frames = root["frames"].as_array();
    frames.into_iter().flatten().any(|frame| side_data(frame).any(|kind| kind.contains("2094-40")))
}

fn video_stream(stream: &Value) -> VideoStream {
    let width = dimension(&stream["width"]);
    let height = dimension(&stream["height"]);
    #[allow(clippy::cast_possible_truncation)]
    let aspect_ratio = ratio(&stream["display_aspect_ratio"], ':')
        .or_else(|| {
            let pixel = ratio(&stream["sample_aspect_ratio"], ':').unwrap_or(1.0);
            (width > 0 && height > 0).then(|| f64::from(width) * pixel / f64::from(height))
        })
        .map(|ratio| ratio as f32);
    #[allow(clippy::cast_possible_truncation)]
    let frame_rate =
        ratio(&stream["avg_frame_rate"], '/').or_else(|| ratio(&stream["r_frame_rate"], '/')).map(|rate| rate as f32);
    VideoStream {
        codec: text(&stream["codec_name"]).unwrap_or_default(),
        width,
        height,
        aspect_ratio,
        frame_rate,
        bit_depth: bit_depth(stream),
        bitrate: bitrate(stream),
        hdr: hdr(stream),
    }
}

fn hdr(stream: &Value) -> Vec<HdrFormat> {
    let mut formats = Vec::new();
    match stream["color_transfer"].as_str() {
        Some("arib-std-b67") => formats.push(HdrFormat::Hlg),
        Some("smpte2084") => formats.push(HdrFormat::Hdr10),
        _ => {}
    }
    if side_data(stream).any(|kind| kind.contains("DOVI") || kind.contains("Dolby Vision")) {
        formats.push(HdrFormat::DolbyVision);
    }
    formats
}

fn side_data(value: &Value) -> impl Iterator<Item = &str> {
    value["side_data_list"].as_array().into_iter().flatten().filter_map(|data| data["side_data_type"].as_str())
}

fn audio_stream(stream: &Value) -> AudioStream {
    AudioStream {
        codec: text(&stream["codec_name"]).unwrap_or_default(),
        // Carries "DTS-HD MA", "... + DTS:X", "... + Dolby Atmos".
        profile: text(&stream["profile"]).filter(|profile| !profile.eq_ignore_ascii_case("unknown")),
        channels: integer(&stream["channels"]).and_then(|count| u8::try_from(count).ok()).unwrap_or(0),
        bitrate: bitrate(stream),
        language: language(stream),
        title: tag(stream, "title"),
        default: flag(stream, "default"),
    }
}

fn subtitle_stream(stream: &Value) -> SubtitleStream {
    SubtitleStream {
        codec: text(&stream["codec_name"]).unwrap_or_default(),
        language: language(stream),
        // The domain has no SDH field; an untitled track at least says it in its title.
        title: tag(stream, "title").or_else(|| flag(stream, "hearing_impaired").then(|| "SDH".to_owned())),
        default: flag(stream, "default"),
        forced: flag(stream, "forced"),
    }
}

fn language(stream: &Value) -> Option<String> {
    let language = tag(stream, "language")?.to_lowercase();
    (language != "und").then(|| to_two_letters(&language))
}

fn flag(stream: &Value, name: &str) -> bool {
    integer(&stream["disposition"][name]) == Some(1)
}

/// Containers differ in the case of tag names.
fn tag(stream: &Value, name: &str) -> Option<String> {
    let tags = stream["tags"].as_object()?;
    tags.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).and_then(|(_, value)| text(value))
}

/// Matroska has no stream bitrate but usually a statistics tag.
fn bitrate(stream: &Value) -> Option<u64> {
    let from_tag = || ["BPS", "BPS-eng"].iter().find_map(|name| tag(stream, name)?.parse().ok());
    integer(&stream["bit_rate"]).or_else(from_tag).filter(|bits| *bits > 0)
}

fn bit_depth(stream: &Value) -> Option<u8> {
    let raw = integer(&stream["bits_per_raw_sample"]).and_then(|bits| u8::try_from(bits).ok()).filter(|bits| *bits > 0);
    raw.or_else(|| {
        // "yuv420p", "yuv420p10le", "p010le"
        let format = stream["pix_fmt"].as_str()?;
        let depth = [("p16", 16), ("p12", 12), ("p012", 12), ("p10", 10), ("p010", 10)];
        let deep = depth.iter().find(|(part, _)| format.contains(part)).map(|(_, bits)| *bits);
        deep.or_else(|| format.starts_with("yuv").then_some(8))
    })
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
}

/// ffprobe writes many numbers as text.
fn integer(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn dimension(value: &Value) -> u32 {
    integer(value).and_then(|pixels| u32::try_from(pixels).ok()).unwrap_or(0)
}

fn positive(value: &Value) -> Option<f64> {
    let number = value.as_f64().or_else(|| value.as_str()?.parse().ok())?;
    (number.is_finite() && number > 0.0).then_some(number)
}

/// "16:9" or "24000/1001"; `None` for "0/0".
fn ratio(value: &Value, separator: char) -> Option<f64> {
    let (top, bottom) = value.as_str()?.split_once(separator)?;
    let result = top.parse::<f64>().ok()? / bottom.parse::<f64>().ok()?;
    (result.is_finite() && result > 0.0).then_some(result)
}
