//! `tvshow.nfo`, with `<tvshow>` as root.

use std::collections::BTreeMap;

use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::Timestamp;
use mm_domain::metadata::{ExternalId, Provider};
use mm_domain::profile::MediaServer;
use mm_domain::tv::{ShowMetadata, ShowStatus};

use crate::document;
use crate::error::NfoError;
use crate::fields::artwork::{self, ArtworkUrl};
use crate::fields::{common, ids, people, ratings, values};
use crate::links::Subject;
use crate::options::{EMBY_AND_JELLYFIN, OffsetAt, ReadNfo, WriteOptions};
use crate::xml::Element;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShowNfo {
    pub metadata: ShowMetadata,
    /// By season number.
    pub seasons: BTreeMap<u32, SeasonText>,
    /// All episodes were watched.
    pub watched: bool,
    pub user_rating: Option<f32>,
    pub note: Option<String>,
    /// The show is locked as a whole.
    pub locked: bool,
    pub added: Option<Timestamp>,
    /// Empty when writing keeps the links of the existing file.
    pub artwork: Vec<ArtworkUrl>,
}

/// What `tvshow.nfo` says about a season.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SeasonText {
    pub title: Option<String>,
    pub plot: Option<String>,
}

const ROOT: &str = "tvshow";

const OWN: &[&[&str]] = &[
    &[
        "title",
        "originaltitle",
        "showtitle",
        "sorttitle",
        "sortname",
        "year",
        "ratings",
        "rating",
        "votes",
        "runtime",
        "namedseason",
        "seasonplot",
        "premiered",
        "status",
        "enddate",
        "genre",
        "studio",
        "country",
        "tag",
        "trailer",
    ],
    common::PLOT,
    common::CERTIFICATION,
    common::WATCHED,
    common::ADDED_AND_LOCK,
    artwork::OWN,
    ids::OWN,
    people::OWN,
];

/// # Errors
/// When the file is no show NFO or exceeds the limits.
pub fn read(bytes: &[u8], offset_at: OffsetAt) -> Result<ReadNfo<ShowNfo>, NfoError> {
    document::read_single(bytes, ROOT, Subject::Show, |root| read_root(root, offset_at))
}

/// `existing` is the content of the file this one replaces.
///
/// # Errors
/// When `existing` is not blank and cannot be read as a show NFO.
pub fn write(nfo: &ShowNfo, existing: Option<&[u8]>, options: &WriteOptions) -> Result<String, NfoError> {
    document::write_single(ROOT, Subject::Show, existing, OWN, |root, existing| fill(root, nfo, existing, options))
}

fn read_root(root: &Element, offset_at: OffsetAt) -> ShowNfo {
    let first_aired = root.first_text(&["premiered", "aired", "releasedate"]).and_then(|text| values::date(&text));
    let year = root.child_text("year").and_then(|text| values::year(&text));
    let user = common::read_user_state(root, offset_at);
    ShowNfo {
        metadata: ShowMetadata {
            title: root.first_text(&["title", "showtitle"]).unwrap_or_default(),
            original_title: root.child_text("originaltitle"),
            sort_title: root.first_text(&["sorttitle", "sortname"]),
            tagline: root.child_text("tagline"),
            plot: common::read_plot(root),
            outline: root.child_text("outline"),
            year: year.or(first_aired.and_then(|date| date.year().try_into().ok())),
            first_aired,
            ended: root.child_text("enddate").and_then(|text| values::date(&text)),
            status: root.child_text("status").and_then(|text| read_status(&text)),
            runtime_minutes: root.child_text("runtime").and_then(|text| values::positive(&text)),
            certification: common::read_certification(root),
            genres: common::read_list(root, "genre"),
            tags: root.child_texts("tag"),
            studios: common::read_list(root, "studio"),
            countries: common::read_list(root, "country"),
            ratings: ratings::read(root),
            ids: ids::read(root, Subject::Show),
            cast: people::read_cast(root),
            crew: people::read_crew(root),
            trailers: common::read_trailers(root),
        },
        seasons: read_seasons(root),
        watched: user.watched,
        user_rating: user.rating,
        note: user.note,
        locked: common::read_locked(root),
        added: common::read_added(root, offset_at),
        artwork: artwork::read(root, ArtworkKind::Poster),
    }
}

fn read_seasons(root: &Element) -> BTreeMap<u32, SeasonText> {
    let mut seasons: BTreeMap<u32, SeasonText> = BTreeMap::new();
    for element in root.children() {
        let Some(number) = element.attribute("number").and_then(values::whole) else { continue };
        let text = Some(element.text()).filter(|text| !text.is_empty());
        if text.is_none() {
            continue;
        }
        if element.is("namedseason") {
            seasons.entry(number).or_default().title = text;
        } else if element.is("seasonplot") {
            seasons.entry(number).or_default().plot = text;
        }
    }
    seasons
}

fn read_status(text: &str) -> Option<ShowStatus> {
    match text.to_ascii_lowercase().as_str() {
        "continuing" | "returning series" | "in production" | "running" | "pilot" => Some(ShowStatus::Continuing),
        "ended" => Some(ShowStatus::Ended),
        "canceled" | "cancelled" => Some(ShowStatus::Canceled),
        "planned" | "upcoming" | "unreleased" | "to be determined" => Some(ShowStatus::Planned),
        _ => None,
    }
}

fn fill(root: &mut Element, nfo: &ShowNfo, existing: Option<&Element>, options: &WriteOptions) {
    let show = &nfo.metadata;
    root.push_text("title", &show.title);
    root.push_option("originaltitle", show.original_title.as_deref());
    root.push_text("showtitle", &show.title);
    root.push_option("sorttitle", show.sort_title.as_deref());
    root.push_value("year", show.year);
    ratings::write(root, &show.ratings);
    root.push_value("userrating", nfo.user_rating);
    root.push_option("outline", show.outline.as_deref());
    root.push_option("plot", show.plot.as_deref());
    root.push_option("tagline", show.tagline.as_deref());
    root.push_value("runtime", show.runtime_minutes);
    artwork::write(root, &nfo.artwork, existing, options);
    write_seasons(root, &nfo.seasons);
    common::write_certification(root, show.certification.as_ref(), existing);
    if options.serves(MediaServer::Kodi) {
        root.push_text("episodeguide", &episode_guide(&show.ids));
    }
    super::write_main_id(root, &show.ids);
    root.push_option("imdbid", ids::find(&show.ids, &Provider::Imdb));
    root.push_option("tmdbid", ids::find(&show.ids, &Provider::Tmdb));
    ids::write_unique_ids(root, &show.ids);
    root.push_option("premiered", show.first_aired.map(values::date_text).as_deref());
    write_status(root, show, existing, options);
    root.push_value("watched", Some(nfo.watched));
    root.push_value("playcount", Some(u8::from(nfo.watched)));
    root.push_all("genre", &show.genres);
    root.push_all("studio", &show.studios);
    root.push_all("country", &show.countries);
    root.push_all("tag", &show.tags);
    if options.writes_cast(existing) {
        people::write_cast(root, &show.cast);
    }
    people::write_writers_and_directors(root, &show.crew);
    people::write_other_crew(root, &show.crew);
    common::write_trailers(root, &show.trailers, options);
    common::write_added(root, nfo.added, options);
    common::write_lock(root, nfo.locked, existing, options);
    root.push_option("user_note", nfo.note.as_deref());
}

fn write_seasons(root: &mut Element, seasons: &BTreeMap<u32, SeasonText>) {
    let mut push = |name, number: &u32, text: &Option<String>| {
        if let Some(text) = text.as_deref().filter(|text| !text.trim().is_empty()) {
            root.push(Element::with_text(name, text).with_attribute("number", &number.to_string()));
        }
    };
    for (number, season) in seasons {
        push("namedseason", number, &season.title);
    }
    for (number, season) in seasons {
        push("seasonplot", number, &season.plot);
    }
}

/// Servers know only two states: a canceled show has ended, and a planned one is best left open.
fn write_status(root: &mut Element, show: &ShowMetadata, existing: Option<&Element>, options: &WriteOptions) {
    match show.status {
        Some(ShowStatus::Continuing) => root.push_text("status", "Continuing"),
        Some(ShowStatus::Ended | ShowStatus::Canceled) => {
            root.push_text("status", "Ended");
            if options.writes("enddate", EMBY_AND_JELLYFIN, existing) {
                root.push_option("enddate", show.ended.map(values::date_text).as_deref());
            }
        }
        Some(ShowStatus::Planned) | None => {}
    }
}

/// Kodi's scrapers find the episodes with this JSON object of ids.
fn episode_guide(ids: &[ExternalId]) -> String {
    let is_plain = |text: &str| text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte));
    let entries: Vec<String> = ids
        .iter()
        .map(|id| (id.provider.as_str(), id.value.as_str()))
        .filter(|(provider, value)| is_plain(provider) && is_plain(value))
        .map(|(provider, value)| format!("\"{provider}\":\"{value}\""))
        .collect();
    if entries.is_empty() { String::new() } else { format!("{{{}}}", entries.join(",")) }
}
