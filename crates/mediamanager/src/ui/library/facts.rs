//! Words for the facts of a title: filter values and table cells.

use mm_domain::release::{MediaSource, Resolution};
use mm_domain::streams::HdrFormat;

use crate::app::criteria::{Criterion, Facet};
use crate::app::field::Field;
use crate::app::i18n::{self, decimal, t, tr};
use crate::app::title::{Title, TitleRow};

pub fn facet_text(facet: Facet) -> &'static str {
    match facet {
        Facet::Watched => t("facet.watched"),
        Facet::Genre => t("facet.genre"),
        Facet::Year => t("sort.year"),
        Facet::Rating => t("sort.rating"),
        Facet::Resolution => t("library.resolution"),
        Facet::Hdr => "HDR",
        Facet::Codec => t("facet.codec"),
        Facet::Audio => t("facet.audio"),
        Facet::Source => t("facet.source"),
        Facet::Tag => t("facet.tag"),
        Facet::Files => t("facet.files"),
    }
}

pub fn criterion_text(criterion: &Criterion) -> String {
    match criterion {
        Criterion::Watched(true) => t("facet.is_watched").to_owned(),
        Criterion::Watched(false) => t("facet.not_watched").to_owned(),
        Criterion::Genre(name) | Criterion::Tag(name) => name.clone(),
        Criterion::Decade(year) => tr("facet.decade", &[("n", year)]),
        Criterion::Rating(0) => tr("facet.below", &[("n", &5)]),
        Criterion::Rating(9) => tr("facet.from", &[("n", &9)]),
        Criterion::Rating(points) => {
            let from = f32::from(*points);
            format!("{}–{}", decimal(from), decimal(from + 0.9))
        }
        Criterion::Resolution(resolution) => resolution_text(*resolution).to_owned(),
        Criterion::Hdr(format) => hdr_text(*format).to_owned(),
        Criterion::Codec(codec) => codec_text(codec),
        Criterion::Audio(code) => i18n::language(code),
        Criterion::Source(source) => source_text(*source).to_owned(),
        Criterion::VideoGone => t("facet.video_gone").to_owned(),
        Criterion::NoNumber => t("facet.no_number").to_owned(),
    }
}

pub fn field_text(field: Field) -> &'static str {
    match field {
        Field::Added => t("library.added"),
        Field::Title => t("sort.title"),
        Field::Year => t("sort.year"),
        Field::Runtime => t("sort.runtime"),
        Field::Seasons => t("library.seasons"),
        Field::Episodes => t("library.episodes"),
        Field::Resolution => t("library.resolution"),
        Field::Codec => t("facet.codec"),
        Field::Genres => t("facet.genre"),
        Field::Rating => t("sort.rating"),
        Field::Watched => t("facet.watched"),
        Field::Gaps => t("library.gaps"),
        Field::File => t("library.file"),
        Field::Size => t("library.bytes"),
    }
}

/// The text of a table cell; empty for what is unknown, and for the fields that show icons.
pub fn cell_text(title: &Title, field: Field) -> String {
    let text = match (field, &title.row) {
        (Field::Added, _) => Some(i18n::date(title.added())),
        (Field::Year, _) => title.year().map(|year| year.to_string()),
        (Field::Runtime, _) => title
            .runtime_minutes()
            .map(|minutes| tr("common.duration", &[("h", &(minutes / 60)), ("m", &(minutes % 60))])),
        (Field::Seasons, TitleRow::Show(row)) => Some(row.season_count.to_string()),
        (Field::Episodes, TitleRow::Show(row)) => Some(row.episode_count.to_string()),
        (Field::Resolution, _) => title.resolution().map(|resolution| resolution_text(resolution).to_owned()),
        (Field::Codec, _) => title.codec().map(codec_text),
        (Field::Genres, _) => Some(title.genres().join(", ")),
        (Field::Rating, _) => title.rating().map(decimal),
        (Field::Watched, TitleRow::Show(row)) if !title.is_watched() && row.watched_count > 0 => {
            Some(format!("{}/{}", row.watched_count, row.episode_count))
        }
        (Field::File, _) => Some(title.file_name.to_string()),
        (Field::Size, _) => title.size().map(i18n::size),
        _ => None,
    };
    text.unwrap_or_default()
}

fn resolution_text(resolution: Resolution) -> &'static str {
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

fn hdr_text(format: HdrFormat) -> &'static str {
    match format {
        HdrFormat::Hlg => "HLG",
        HdrFormat::Hdr10 => "HDR10",
        HdrFormat::Hdr10Plus => "HDR10+",
        HdrFormat::DolbyVision => "Dolby Vision",
    }
}

fn source_text(source: MediaSource) -> &'static str {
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
fn codec_text(codec: &str) -> String {
    match codec.to_lowercase().as_str() {
        "h264" | "avc" | "x264" => "H.264".to_owned(),
        "hevc" | "h265" | "x265" => "H.265".to_owned(),
        "mpeg2video" => "MPEG-2".to_owned(),
        "mpeg4" => "MPEG-4".to_owned(),
        other => other.to_uppercase(),
    }
}
