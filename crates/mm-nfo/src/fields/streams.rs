//! `fileinfo/streamdetails`: what the servers show before they analysed the video themselves.

use mm_domain::languages;
use mm_domain::release::Resolution;
use mm_domain::streams::{AudioStream, HdrFormat, MediaInfo, SubtitleStream, VideoStream};

use super::values;
use crate::xml::Element;

const VIDEO_CODECS: [(&str, &str); 5] =
    [("avc", "h264"), ("h265", "hevc"), ("mpeg-1", "mpeg1"), ("mpeg-2", "mpeg2"), ("mpeg-4", "mpeg4")];

/// The name in the NFO, and the codec and profile it stands for.
const AUDIO_PROFILES: [(&str, &str, &str); 7] = [
    ("dtshd_ma_x_imax", "dts", "DTS:X IMAX"),
    ("dtshd_ma_x", "dts", "DTS:X"),
    ("dtshd_ma", "dts", "DTS-HD MA"),
    ("dtshd_hra", "dts", "DTS-HD HRA"),
    ("dca", "dts", ""),
    ("truehd_atmos", "truehd", "Dolby Atmos"),
    ("eac3_ddp_atmos", "eac3", "Dolby Atmos"),
];

const HDR: [(&str, HdrFormat); 4] = [
    ("dolbyvision", HdrFormat::DolbyVision),
    ("hdr10plus", HdrFormat::Hdr10Plus),
    ("hdr10", HdrFormat::Hdr10),
    ("hlg", HdrFormat::Hlg),
];

pub fn read(root: &Element) -> Option<MediaInfo> {
    let details = root.child("fileinfo")?.child("streamdetails")?;
    let video = details.child("video");
    let info = MediaInfo {
        duration_secs: video.and_then(|video| values::positive(&video.child_text("durationinseconds")?)),
        video: video.and_then(read_video),
        audio: details.children_named("audio").filter_map(read_audio).collect(),
        subtitles: details.children_named("subtitle").filter_map(read_subtitle).collect(),
        ..Default::default()
    };
    (info != MediaInfo::default()).then_some(info)
}

fn read_video(element: &Element) -> Option<VideoStream> {
    let number = |name| element.child_text(name).and_then(|text| values::positive(&text));
    let hdr =
        element.child_text("hdrtype").and_then(|name| HDR.iter().find(|(known, _)| name.eq_ignore_ascii_case(known)));
    Some(VideoStream {
        codec: element.child_text("codec").map_or_default(|codec| video_codec(&codec)),
        width: number("width")?,
        height: number("height")?,
        aspect_ratio: element.child_text("aspect").and_then(|text| values::decimal(&text)).filter(|ratio| *ratio > 0.0),
        frame_rate: None,
        bit_depth: None,
        bitrate: None,
        hdr: hdr.map(|(_, format)| *format).into_iter().collect(),
    })
}

fn read_audio(element: &Element) -> Option<AudioStream> {
    let name = element.child_text("codec")?.to_lowercase();
    let known = AUDIO_PROFILES.iter().find(|(known, _, _)| *known == name);
    let (codec, profile) = known.map_or((name.as_str(), ""), |(_, codec, profile)| (codec, profile));
    Some(AudioStream {
        codec: codec.to_owned(),
        profile: Some(profile.to_owned()).filter(|profile| !profile.is_empty()),
        channels: element.child_text("channels").and_then(|text| values::positive(&text)).unwrap_or(0),
        bitrate: None,
        language: read_language(element),
        title: None,
        default: false,
    })
}

fn read_subtitle(element: &Element) -> Option<SubtitleStream> {
    Some(SubtitleStream {
        codec: element.child_text("codec").unwrap_or_default(),
        language: Some(read_language(element)?),
        title: None,
        default: false,
        forced: false,
    })
}

fn read_language(element: &Element) -> Option<String> {
    element.child_text("language").map(|language| languages::to_two_letters(&language))
}

/// Without technical data, the details of the existing file stay.
pub fn write(root: &mut Element, info: Option<&MediaInfo>, existing: Option<&Element>) {
    let Some(info) = info.filter(|info| info.video.is_some() || !info.audio.is_empty()) else {
        if let Some(fileinfo) = existing.and_then(|existing| existing.child("fileinfo")) {
            root.push(fileinfo.clone());
        }
        return;
    };
    let mut details = Element::new("streamdetails");
    if let Some(video) = &info.video {
        details.push(video_element(video, info.duration_secs));
    }
    for audio in &info.audio {
        let mut element = Element::new("audio");
        element.push_text("codec", &audio_codec(audio));
        element.push_option("language", audio.language.as_deref().map(languages::to_three_letters).as_deref());
        element.push_value("channels", Some(audio.channels).filter(|channels| *channels > 0));
        details.push(element);
    }
    for language in info.subtitles.iter().filter_map(|subtitle| subtitle.language.as_deref()) {
        let mut element = Element::new("subtitle");
        element.push_text("language", &languages::to_three_letters(language));
        details.push(element);
    }
    let mut fileinfo = Element::new("fileinfo");
    fileinfo.push(details);
    root.push(fileinfo);
}

fn video_element(video: &VideoStream, duration_secs: Option<u32>) -> Element {
    let resolution = match video.resolution() {
        Resolution::P4320 => "8K",
        Resolution::P2160 => "4K",
        Resolution::P1440 => "1440",
        Resolution::P1080 => "1080",
        Resolution::P720 => "720",
        Resolution::P576 => "576",
        Resolution::Sd => "480",
    };
    // Dolby Vision often has an HDR10 base layer; servers want the best format.
    let hdr = HDR.iter().find(|(_, format)| video.hdr.contains(format));
    let mut element = Element::new("video");
    element.push_text("codec", &video_codec(&video.codec));
    element.push_option("aspect", video.aspect_ratio.map(|ratio| format!("{ratio:.2}")).as_deref());
    element.push_value("width", Some(video.width));
    element.push_value("height", Some(video.height));
    element.push_text("resolution", resolution);
    element.push_option("hdrtype", hdr.map(|(name, _)| *name));
    element.push_value("durationinseconds", duration_secs);
    element
}

fn video_codec(codec: &str) -> String {
    let codec = codec.to_lowercase();
    VIDEO_CODECS.iter().find(|(from, _)| *from == codec).map_or(codec, |(_, to)| (*to).to_owned())
}

/// `ffprobe` reports profiles such as "DTS-HD MA + DTS:X IMAX" or "Dolby Digital Plus + Dolby Atmos".
fn audio_codec(audio: &AudioStream) -> String {
    let codec = audio.codec.to_lowercase();
    let profile = audio.profile.as_deref().unwrap_or_default().to_lowercase();
    let is_atmos = profile.contains("atmos");
    let name = match codec.as_str() {
        "dts" if profile.contains("imax") => "dtshd_ma_x_imax",
        "dts" if profile.contains("dts:x") || profile.contains("dts-x") => "dtshd_ma_x",
        "dts" if profile.contains("hd ma") => "dtshd_ma",
        "dts" if profile.contains("hra") => "dtshd_hra",
        "dts" | "dts-es" | "dts-96/24" => "dca",
        "dtshd-ma" => "dtshd_ma",
        "dtshd-hra" => "dtshd_hra",
        "dts-x" => "dtshd_ma_x",
        "dts-x-imax" => "dtshd_ma_x_imax",
        "truehd/atmos" => "truehd_atmos",
        "truehd" if is_atmos => "truehd_atmos",
        "eac3/atmos" => "eac3_ddp_atmos",
        "eac3" if is_atmos => "eac3_ddp_atmos",
        "ac3ex" => "ac3",
        "adpcm_ms" => "pcm",
        other if other.starts_with("pcm_") => "pcm",
        other => other,
    };
    name.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_names_are_those_kodi_knows_and_stay_stable() {
        let cases = [
            ("dts", "DTS-HD MA + DTS:X IMAX", "dtshd_ma_x_imax"),
            ("dts", "DTS-HD MA + DTS:X", "dtshd_ma_x"),
            ("dts", "DTS-HD MA", "dtshd_ma"),
            ("dts", "DTS-HD HRA", "dtshd_hra"),
            ("DTS", "DTS-ES", "dca"),
            ("truehd", "Dolby TrueHD + Dolby Atmos", "truehd_atmos"),
            ("eac3", "Dolby Digital Plus + Dolby Atmos", "eac3_ddp_atmos"),
            ("pcm_s16le", "", "pcm"),
            ("aac", "LC", "aac"),
        ];
        for (codec, profile, expected) in cases {
            let mut element = Element::new("audio");
            let stream = AudioStream {
                codec: codec.to_owned(),
                profile: Some(profile.to_owned()),
                channels: 6,
                bitrate: None,
                language: None,
                title: None,
                default: false,
            };
            assert_eq!(audio_codec(&stream), expected);
            element.push_text("codec", expected);
            assert_eq!(audio_codec(&read_audio(&element).unwrap()), expected, "read and written again");
        }
    }
}
