//! Tokens about the video file itself.

use mm_domain::files::{FileRole, MediaFile};
use mm_domain::release::{MediaSource, Resolution};
use mm_domain::streams::{AudioStream, HdrFormat, MediaInfo, VideoStream};

use super::{Token, Value};

/// `files` are all files of the item: subtitle files count as subtitle languages too.
pub fn value(token: Token, video: Option<&MediaFile>, files: &[MediaFile], source: Option<MediaSource>) -> Value {
    let info = video.and_then(|video| video.info.as_ref());
    let audio = info.map_or_default(|info| info.audio.as_slice());
    let text = match token {
        Token::AudioCodecList => return list(audio.iter().map(audio_codec)),
        Token::AudioLanguageList => return list(audio.iter().filter_map(|stream| stream.language.clone())),
        Token::SubtitleLanguageList => return list(subtitle_languages(info, files)),
        Token::MediaSource => source.map(source_name).map(str::to_owned),
        Token::FileSize => video.map(|video| file_size(video.size)),
        _ => {
            let audio = audio.iter().find(|stream| stream.default).or(audio.first());
            audio_value(token, audio).or_else(|| video_value(token, info?.video.as_ref()?))
        }
    };
    Value::Text(text.unwrap_or_default())
}

fn video_value(token: Token, video: &VideoStream) -> Option<String> {
    Some(match token {
        Token::VideoCodec => match video.codec.to_lowercase().as_str() {
            "hevc" => "h265".to_owned(),
            codec => codec.to_owned(),
        },
        Token::VideoFormat => resolution_name(video.resolution()).to_owned(),
        Token::VideoResolution => format!("{}x{}", video.width, video.height),
        Token::AspectRatio => format!("{:.2}", video.aspect_ratio?),
        Token::VideoBitDepth => video.bit_depth?.to_string(),
        Token::FrameRate => {
            let rate = format!("{:.3}", video.frame_rate?);
            rate.trim_end_matches('0').trim_end_matches('.').to_owned()
        }
        Token::Hdr => "HDR".to_owned().repeat(usize::from(!video.hdr.is_empty())),
        Token::HdrFormat => {
            let mut formats = video.hdr.clone();
            formats.sort_unstable_by(|left, right| right.cmp(left));
            formats.into_iter().map(hdr_name).collect::<Vec<_>>().join(" ")
        }
        // shortcut: the domain has no 3D information, so `3Dformat` is always empty; fill it once the probe reads it.
        _ => return None,
    })
}

fn audio_value(token: Token, audio: Option<&AudioStream>) -> Option<String> {
    let audio = audio?;
    match token {
        Token::AudioCodec => Some(audio_codec(audio)),
        Token::AudioChannels => Some(format!("{}ch", audio.channels)),
        Token::AudioChannelsDot => Some(match audio.channels {
            channels @ (3 | 6 | 7 | 8) => format!("{}.1", channels - 1),
            channels => format!("{channels}.0"),
        }),
        Token::AudioLanguage => audio.language.clone(),
        _ => None,
    }
}

fn audio_codec(audio: &AudioStream) -> String {
    let codec = match audio.codec.to_lowercase().as_str() {
        "truehd" => "TrueHD".to_owned(),
        "opus" => "Opus".to_owned(),
        "vorbis" => "Vorbis".to_owned(),
        codec if codec.starts_with("pcm") => "PCM".to_owned(),
        codec => codec.to_uppercase(),
    };
    match audio.profile.as_deref() {
        Some(profile) if profile.to_lowercase().contains("atmos") => format!("{codec} Atmos"),
        Some(profile) if codec == "DTS" && profile.starts_with("DTS") => profile.to_owned(),
        _ => codec,
    }
}

fn subtitle_languages(info: Option<&MediaInfo>, files: &[MediaFile]) -> Vec<String> {
    let streams = info.into_iter().flat_map(|info| &info.subtitles).filter_map(|stream| stream.language.clone());
    let files = files.iter().filter(|file| !file.missing).filter_map(|file| match &file.role {
        // Without a region, as those inside the video.
        FileRole::Subtitle(tags) => tags.language.as_ref().and_then(|code| code.split('-').next()).map(str::to_owned),
        _ => None,
    });
    streams.chain(files).collect()
}

fn list(entries: impl IntoIterator<Item = String>) -> Value {
    let mut unique: Vec<String> = Vec::new();
    for entry in entries {
        if !unique.contains(&entry) {
            unique.push(entry);
        }
    }
    Value::List(unique)
}

#[must_use]
pub fn resolution_name(resolution: Resolution) -> &'static str {
    match resolution {
        Resolution::Sd => "480p",
        Resolution::P576 => "576p",
        Resolution::P720 => "720p",
        Resolution::P1080 => "1080p",
        Resolution::P1440 => "1440p",
        Resolution::P2160 => "2160p",
        Resolution::P4320 => "4320p",
    }
}

fn hdr_name(format: HdrFormat) -> &'static str {
    match format {
        HdrFormat::Hlg => "HLG",
        HdrFormat::Hdr10 => "HDR10",
        HdrFormat::Hdr10Plus => "HDR10+",
        HdrFormat::DolbyVision => "Dolby Vision",
    }
}

fn source_name(source: MediaSource) -> &'static str {
    match source {
        MediaSource::UhdBluray => "UHD BluRay",
        MediaSource::Bluray => "BluRay",
        MediaSource::HdDvd => "HD-DVD",
        MediaSource::Dvd => "DVD",
        MediaSource::DvdScreener => "DVDSCR",
        MediaSource::WebDl => "WEB-DL",
        MediaSource::WebRip => "WEBRip",
        MediaSource::Stream => "Stream",
        MediaSource::HdRip => "HDRip",
        MediaSource::Tv => "HDTV",
        MediaSource::DVhs => "D-VHS",
        MediaSource::Vhs => "VHS",
        MediaSource::LaserDisc => "LaserDisc",
        MediaSource::R5 => "R5",
        MediaSource::Telecine => "TC",
        MediaSource::Telesync => "TS",
        MediaSource::Cam => "CAM",
    }
}

fn file_size(bytes: u64) -> String {
    const MB: u64 = 1_000_000;
    if bytes >= 1000 * MB {
        let tenths = (bytes + 50 * MB) / (100 * MB);
        format!("{}.{} GB", tenths / 10, tenths % 10)
    } else {
        format!("{} MB", bytes.div_ceil(MB))
    }
}
