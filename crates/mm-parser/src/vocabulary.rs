//! The words that describe a release instead of naming its content.

use mm_domain::release::{Edition, MediaSource, Resolution};

use crate::text::is_number;
use crate::tokens::Token;

/// How sure a word marks the end of the title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    /// Never part of a title.
    Strong,
    /// Ends the title unless ordinary words follow: "Extended" in "Extended Family" does not.
    Weak,
    /// `german`: like `Weak`, but "The Good German (2006)" keeps it.
    German,
    /// Ordinary words ("Charlotte's Web", "Johnny English") that only count together with other markers.
    Ordinary,
}

/// The marker of every token, `None` for ordinary words.
pub fn mark(tokens: &[Token]) -> Vec<Option<Marker>> {
    let mut markers = vec![None; tokens.len()];
    let mut position = 0;
    while position < tokens.len() {
        let (marker, length) = marker_at(tokens, position);
        markers[position..position + length].fill(marker);
        position += length;
    }
    markers
}

fn marker_at(tokens: &[Token], position: usize) -> (Option<Marker>, usize) {
    if let Some((edition, length)) = edition_at(tokens, position) {
        return (Some(if edition == Edition::Unrated { Marker::Strong } else { Marker::Weak }), length);
    }
    let word = tokens[position].lower.as_str();
    if let Some(next) = tokens.get(position + 1)
        && is_split_marker(word, &next.lower)
    {
        return (Some(Marker::Strong), 2);
    }
    (marker_of(word), 1)
}

/// Markers that are written with a separator: `WEB-DL`, `H.264`, `23.976fps`.
fn is_split_marker(first: &str, second: &str) -> bool {
    match first {
        "web" => matches!(second, "dl" | "rip" | "hd"),
        "blu" => second == "ray",
        "h" | "x" => matches!(second, "264" | "265"),
        "dts" => matches!(second, "hd" | "x"),
        "hd" => matches!(second, "rip" | "dvd" | "tv" | "ts" | "tc"),
        "dvd" => matches!(second, "rip" | "scr"),
        "bd" | "br" => second == "rip",
        "24" => matches!(second.trim_end_matches("fps"), "000" | "00"),
        "23" => matches!(second.trim_end_matches("fps"), "976" | "98"),
        _ => false,
    }
}

fn marker_of(word: &str) -> Option<Marker> {
    let marker = match word {
        "480i" | "480p" | "576i" | "576p" | "360p" | "720" | "720i" | "720p" | "1080" | "1080i" | "1080p" | "1440p"
        | "2160i" | "2160p" | "4320p" | "4k" | "8k" | "uhd" | "3d" | "8bit" | "10bit" | "12bit" | "microhd"
        | "bluray" | "blueray" | "bdrip" | "brrip" | "bdremux" | "bd25" | "bd50" | "webrip" | "webdl" | "webhd"
        | "hdtv" | "hdtvrip" | "pdtv" | "sdtv" | "dtv" | "dsr" | "tvrip" | "dvbrip" | "dvdrip" | "dvdr" | "dvdscr"
        | "dvdscreener" | "dvd5" | "dvd9" | "hddvd" | "vhsrip" | "ldrip" | "screener" | "telesync" | "telecine"
        | "hdts" | "hdtc" | "hdrip" | "remux" | "workprint" | "x264" | "x265" | "h264" | "h265" | "hevc" | "avc"
        | "av1" | "xvid" | "divx" | "ac3" | "ac3d" | "ac3ld" | "ac3md" | "eac3" | "dts" | "dtsd" | "dtshd" | "dtsx"
        | "truehd" | "atmos" | "flac" | "aac" | "mp3" | "dd20" | "dd51" | "dd" | "ddp" | "hdr" | "hdr10" | "hdr10+"
        | "multisubs" | "repack" | "rerip" | "amzn" | "netflixhd" | "ituneshd" | "nfofix" => Marker::Strong,
        "hd" | "sd" | "ts" | "tc" | "ld" | "md" | "dl" | "ma" | "dvd" | "ntsc" | "pal" | "vhs" | "r5" | "fps"
        | "dubbed" | "subbed" | "subs" | "complete" | "custom" | "dc" | "docu" | "doku" | "internal" | "limited"
        | "local" | "multi" | "proper" | "read" | "retail" | "xxx" => Marker::Weak,
        "german" | "ger" | "deu" => Marker::German,
        "english" | "eng" | "web" | "cam" => Marker::Ordinary,
        _ if dimensions_of(word).is_some() || is_audio_with_channels(word) => Marker::Strong,
        _ => return None,
    };
    Some(marker)
}

/// `AAC5`, `DDP5` from `AAC5.1`.
fn is_audio_with_channels(word: &str) -> bool {
    let codec = word.trim_end_matches(|character: char| character.is_ascii_digit());
    codec.len() < word.len() && matches!(codec, "aac" | "dd" | "ddp" | "dts" | "flac" | "truehd")
}

/// `1920x1080`; smaller numbers are episodes (`1x02`).
fn dimensions_of(word: &str) -> Option<(u32, u32)> {
    let (width, height) = word.split_once('x')?;
    let is_side = |side: &str| (3..=4).contains(&side.len()) && is_number(side);
    if is_side(width) && is_side(height) { Some((width.parse().ok()?, height.parse().ok()?)) } else { None }
}

pub fn resolution_of(word: &str) -> Option<Resolution> {
    Some(match word {
        "360p" | "480i" | "480p" => Resolution::Sd,
        "576i" | "576p" => Resolution::P576,
        "720" | "720i" | "720p" => Resolution::P720,
        "1080" | "1080i" | "1080p" => Resolution::P1080,
        "1440p" => Resolution::P1440,
        "2160i" | "2160p" | "4k" => Resolution::P2160,
        "4320p" | "8k" => Resolution::P4320,
        _ => return dimensions_of(word).map(|(width, height)| Resolution::from_dimensions(width, height)),
    })
}

/// The source a word names, alone or together with the next one (`WEB-DL`).
pub fn source_at(tokens: &[Token], position: usize) -> Option<MediaSource> {
    let word = tokens[position].lower.as_str();
    let next = tokens.get(position + 1).map_or("", |token| token.lower.as_str());
    Some(match (word, next) {
        ("web", "rip") | ("webrip", _) => MediaSource::WebRip,
        ("web" | "webdl" | "webhd" | "ituneshd" | "netflixhd", _) => MediaSource::WebDl,
        ("blu", "ray")
        | ("bd" | "br", "rip")
        | ("bluray" | "blueray" | "bdrip" | "brrip" | "bdremux" | "bd25" | "bd50", _) => MediaSource::Bluray,
        ("hd", "dvd") | ("hddvd", _) => MediaSource::HdDvd,
        ("dvd", "scr") | ("dvdscr" | "dvdscreener" | "screener", _) => MediaSource::DvdScreener,
        ("dvd" | "dvdrip" | "dvdr" | "dvd5" | "dvd9", _) => MediaSource::Dvd,
        ("hd", "rip") | ("hdrip", _) => MediaSource::HdRip,
        ("hd", "tv") | ("hdtv" | "hdtvrip" | "pdtv" | "sdtv" | "dtv" | "dsr" | "tvrip" | "dvbrip", _) => {
            MediaSource::Tv
        }
        ("d", "vhs") => MediaSource::DVhs,
        ("vhs" | "vhsrip", _) => MediaSource::Vhs,
        ("laserdisc" | "ldrip", _) => MediaSource::LaserDisc,
        ("r5", _) => MediaSource::R5,
        ("hd", "tc") | ("tc" | "hdtc" | "telecine", _) => MediaSource::Telecine,
        ("hd", "ts") | ("ts" | "hdts" | "telesync", _) => MediaSource::Telesync,
        ("cam", _) => MediaSource::Cam,
        _ => return None,
    })
}

/// The edition named at a position and the number of its words.
pub fn edition_at(tokens: &[Token], position: usize) -> Option<(Edition, usize)> {
    let word = |offset: usize| tokens.get(position + offset).map_or("", |token| token.lower.as_str());
    let has_suffix = |offset: usize| matches!(word(offset), "cut" | "edition" | "version" | "collection");
    let with_optional_suffix = |edition, length: usize| Some((edition, length + usize::from(has_suffix(length))));
    let with_suffix = |edition, length: usize| has_suffix(length).then_some((edition, length + 1));
    match word(0) {
        "directors" | "director's" | "director’s" => with_suffix(Edition::DirectorsCut, 1),
        "director" if word(1) == "s" => with_suffix(Edition::DirectorsCut, 2),
        "dc" => Some((Edition::DirectorsCut, 1)),
        "extended" => with_optional_suffix(Edition::Extended, 1),
        "langfassung" => Some((Edition::Extended, 1)),
        "theatrical" => with_optional_suffix(Edition::Theatrical, 1),
        "kinofassung" => Some((Edition::Theatrical, 1)),
        "unrated" => with_optional_suffix(Edition::Unrated, 1),
        "uncut" => with_optional_suffix(Edition::Uncut, 1),
        "imax" => with_optional_suffix(Edition::Imax, 1),
        "remastered" => with_optional_suffix(Edition::Remastered, 1),
        "collectors" | "collector's" | "collector’s" => with_suffix(Edition::Collectors, 1),
        "ultimate" => with_suffix(Edition::Ultimate, 1),
        "final" => with_suffix(Edition::FinalCut, 1),
        "special" => with_suffix(Edition::Special, 1),
        "criterion" => with_optional_suffix(Edition::Criterion, 1),
        "open" if word(1) == "matte" => with_optional_suffix(Edition::OpenMatte, 2),
        _ => None,
    }
}
