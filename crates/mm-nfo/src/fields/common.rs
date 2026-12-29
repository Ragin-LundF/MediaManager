//! Small elements most kinds of NFO have.

use mm_domain::ids::Timestamp;
use mm_domain::metadata::{Certification, Trailer, UserState};
use mm_domain::profile::MediaServer;
use mm_domain::release::MediaSource;

use super::values;
use crate::options::{EMBY_AND_JELLYFIN, OffsetAt, WriteOptions};
use crate::xml::Element;

/// Old files hold several values in one element: "Action / Drama".
pub fn split_list(text: &str) -> impl Iterator<Item = &str> {
    text.split(" / ").map(str::trim).filter(|part| !part.is_empty())
}

pub fn read_list(root: &Element, name: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut values: Vec<String> = Vec::new();
    for text in root.child_texts(name) {
        for value in split_list(&text) {
            if seen.insert(value.to_owned()) {
                values.push(value.to_owned());
            }
        }
    }
    values
}

pub const PLOT: &[&str] = &["plot", "outline", "tagline"];

pub fn read_plot(root: &Element) -> Option<String> {
    root.first_text(&["plot", "overview", "review", "outline"])
}

pub const CERTIFICATION: &[&str] = &["mpaa", "certification"];

pub fn read_certification(root: &Element) -> Option<Certification> {
    let text = root.first_text(&["certification", "mpaa"])?;
    let first = split_list(&text).next()?;
    let (country, value) = match first.split_once(':') {
        Some(("USA", value)) => (Some("US"), value),
        Some(("UK", value)) => (Some("GB"), value),
        Some((country, value)) if country.len() == 2 && country.bytes().all(|byte| byte.is_ascii_uppercase()) => {
            (Some(country), value)
        }
        _ => (None, first),
    };
    let value = value.trim();
    let value = value.strip_prefix("Rated ").unwrap_or(value);
    (!value.is_empty()).then(|| Certification { country: country.map(str::to_owned), value: value.to_owned() })
}

/// An unchanged certification stays as it is in the file, which can hold those of further countries.
pub fn write_certification(root: &mut Element, certification: Option<&Certification>, existing: Option<&Element>) {
    let Some(certification) = certification else { return };
    if let Some(existing) = existing.filter(|root| read_certification(root).as_ref() == Some(certification)) {
        for element in existing.children().filter(|child| CERTIFICATION.iter().any(|name| child.is(name))) {
            root.push(element.clone());
        }
        return;
    }
    let text = match &certification.country {
        Some(country) => format!("{country}:{}", certification.value),
        None => certification.value.clone(),
    };
    root.push_text("mpaa", &text);
    root.push_text("certification", &text);
}

const YOUTUBE: &str = "https://www.youtube.com/watch?v=";
const KODI_YOUTUBE: &str = "plugin://plugin.video.youtube/play/?video_id=";
const OLD_KODI_YOUTUBE: &str = "plugin://plugin.video.youtube/?action=play_video&videoid=";

pub fn read_trailers(root: &Element) -> Vec<Trailer> {
    let trailers = root.children_named("trailer").filter_map(|element| {
        let url = element.text();
        let video = url.strip_prefix(KODI_YOUTUBE).or(url.strip_prefix(OLD_KODI_YOUTUBE));
        let url = video.map_or(url.clone(), |video| format!("{YOUTUBE}{video}"));
        let name = element.attribute("name").unwrap_or_default().to_owned();
        (!url.is_empty()).then_some(Trailer { name, url })
    });
    trailers.collect()
}

/// Kodi plays the first trailer, and `YouTube` videos only through its add-on.
pub fn write_trailers(root: &mut Element, trailers: &[Trailer], options: &WriteOptions) {
    for trailer in trailers.iter().filter(|trailer| !trailer.url.trim().is_empty()) {
        let video = trailer.url.strip_prefix(YOUTUBE).filter(|_| options.serves(MediaServer::Kodi));
        let url = video.map_or(trailer.url.clone(), |video| format!("{KODI_YOUTUBE}{video}"));
        let mut element = Element::with_text("trailer", &url);
        if !trailer.name.trim().is_empty() {
            element = element.with_attribute("name", &trailer.name);
        }
        root.push(element);
    }
}

pub const WATCHED: &[&str] = &["watched", "playcount", "lastplayed", "userrating", "user_note"];

pub fn read_user_state(root: &Element, offset_at: OffsetAt) -> UserState {
    let play_count = root.child_text("playcount").and_then(|text| values::whole(&text)).unwrap_or(0);
    UserState {
        watched: values::flag(root.child_text("watched")).unwrap_or(play_count > 0),
        play_count,
        last_played: root.child_text("lastplayed").and_then(|text| values::timestamp(&text, offset_at)),
        rating: read_user_rating(root),
        note: root.child_text("user_note"),
    }
}

pub fn read_user_rating(root: &Element) -> Option<f32> {
    root.child_text("userrating").and_then(|text| values::decimal(&text)).filter(|rating| *rating > 0.0)
}

pub fn write_watched(root: &mut Element, user: &UserState, options: &WriteOptions) {
    // Kodi takes any count above zero for watched.
    let play_count = if user.watched { user.play_count.max(1) } else { 0 };
    root.push_value("watched", Some(user.watched));
    root.push_value("playcount", Some(play_count));
    root.push_option(
        "lastplayed",
        user.last_played.and_then(|at| values::timestamp_text(at, options.offset_at)).as_deref(),
    );
}

pub const ADDED_AND_LOCK: &[&str] = &["dateadded", "lockdata", "tmm_locked"];

pub fn read_added(root: &Element, offset_at: OffsetAt) -> Option<Timestamp> {
    root.child_text("dateadded").and_then(|text| values::timestamp(&text, offset_at))
}

pub fn write_added(root: &mut Element, added: Option<Timestamp>, options: &WriteOptions) {
    root.push_option("dateadded", added.and_then(|at| values::timestamp_text(at, options.offset_at)).as_deref());
}

pub fn read_locked(root: &Element) -> bool {
    ["lockdata", "tmm_locked"].iter().any(|name| values::flag(root.child_text(name)) == Some(true))
}

pub fn write_lock(root: &mut Element, locked: bool, existing: Option<&Element>, options: &WriteOptions) {
    if locked && options.writes("lockdata", EMBY_AND_JELLYFIN, existing) {
        root.push_text("lockdata", "true");
    }
}

/// The names found in the `source` element of existing files.
const SOURCES: [(&str, MediaSource); 17] = [
    ("UHD_BLURAY", MediaSource::UhdBluray),
    ("BLURAY", MediaSource::Bluray),
    ("HDDVD", MediaSource::HdDvd),
    ("DVD", MediaSource::Dvd),
    ("DVDSCR", MediaSource::DvdScreener),
    ("WEB_DL", MediaSource::WebDl),
    ("WEBRIP", MediaSource::WebRip),
    ("STREAM", MediaSource::Stream),
    ("HDRIP", MediaSource::HdRip),
    ("TV", MediaSource::Tv),
    ("D_VHS", MediaSource::DVhs),
    ("VHS", MediaSource::Vhs),
    ("LASERDISC", MediaSource::LaserDisc),
    ("R5", MediaSource::R5),
    ("TC", MediaSource::Telecine),
    ("TS", MediaSource::Telesync),
    ("CAM", MediaSource::Cam),
];

pub fn read_source(root: &Element) -> Option<MediaSource> {
    let simple = |text: &str| text.replace(['_', '-', ' '], "").to_ascii_uppercase();
    let found = simple(&root.child_text("source")?);
    SOURCES.iter().find(|(name, _)| simple(name) == found).map(|(_, source)| *source)
}

pub fn write_source(root: &mut Element, source: Option<MediaSource>, existing: Option<&Element>) {
    if let Some((name, _)) = SOURCES.iter().find(|(_, known)| Some(*known) == source) {
        root.push_text("source", name);
    } else if let Some(existing) = existing.filter(|existing| read_source(existing).is_none()) {
        // A source of the user's own that has no counterpart here.
        root.push_option("source", existing.child_text("source").as_deref());
    }
}
