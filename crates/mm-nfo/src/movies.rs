//! The NFO of a movie, with `<movie>` as root.

use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::Timestamp;
use mm_domain::metadata::{ExternalId, Provider, UserState};
use mm_domain::movies::{MovieMetadata, SetReference};
use mm_domain::profile::MediaServer;
use mm_domain::release::{Edition, MediaSource};
use mm_domain::streams::MediaInfo;

use crate::document;
use crate::error::NfoError;
use crate::fields::artwork::{self, ArtworkUrl};
use crate::fields::{common, ids, people, ratings, streams, values};
use crate::links::Subject;
use crate::options::{OffsetAt, ReadNfo, WriteOptions};
use crate::xml::Element;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MovieNfo {
    pub metadata: MovieMetadata,
    pub user: UserState,
    /// The movie is locked as a whole.
    pub locked: bool,
    pub added: Option<Timestamp>,
    pub edition: Option<Edition>,
    pub source: Option<MediaSource>,
    pub original_filename: Option<String>,
    /// Empty when writing keeps the links of the existing file.
    pub artwork: Vec<ArtworkUrl>,
    /// `None` when writing keeps the details of the existing file. Subtitle files count as further subtitles. Leave the
    /// duration out for discs.
    pub media_info: Option<MediaInfo>,
}

const ROOT: &str = "movie";

const OWN: &[&[&str]] = &[
    &[
        "title",
        "originaltitle",
        "sorttitle",
        "sortname",
        "year",
        "ratings",
        "rating",
        "votes",
        "top250",
        "set",
        "collectionnumber",
        "runtime",
        "country",
        "premiered",
        "releasedate",
        "genre",
        "studio",
        "tag",
        "trailer",
        "fileinfo",
        "source",
        "edition",
        "original_filename",
        "videoassettitle",
        "languages",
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
/// When the file is no movie NFO or exceeds the limits.
pub fn read(bytes: &[u8], offset_at: OffsetAt) -> Result<ReadNfo<MovieNfo>, NfoError> {
    document::read_single(bytes, ROOT, Subject::Movie, |root| read_root(root, offset_at))
}

/// `existing` is the content of the file this one replaces.
///
/// # Errors
/// When `existing` is not blank and cannot be read as a movie NFO.
pub fn write(nfo: &MovieNfo, existing: Option<&[u8]>, options: &WriteOptions) -> Result<String, NfoError> {
    document::write_single(ROOT, Subject::Movie, existing, OWN, |root, existing| fill(root, nfo, existing, options))
}

fn read_root(root: &Element, offset_at: OffsetAt) -> MovieNfo {
    let release_date = root.first_text(&["premiered", "releasedate"]).and_then(|text| values::date(&text));
    let year = root.child_text("year").and_then(|text| values::year(&text));
    MovieNfo {
        metadata: MovieMetadata {
            title: root.child_text("title").unwrap_or_default(),
            original_title: root.child_text("originaltitle"),
            sort_title: root.first_text(&["sorttitle", "sortname"]),
            tagline: root.child_text("tagline"),
            plot: common::read_plot(root),
            outline: root.child_text("outline"),
            year: year.or(release_date.and_then(|date| date.year().try_into().ok())),
            release_date,
            runtime_minutes: root.child_text("runtime").and_then(|text| values::positive(&text)),
            certification: common::read_certification(root),
            genres: common::read_list(root, "genre"),
            tags: root.child_texts("tag"),
            studios: common::read_list(root, "studio"),
            countries: common::read_list(root, "country"),
            spoken_languages: read_languages(root),
            ratings: ratings::read(root),
            top250: root.child_text("top250").and_then(|text| values::positive(&text)),
            ids: ids::read(root, Subject::Movie),
            cast: people::read_cast(root),
            crew: people::read_crew(root),
            trailers: common::read_trailers(root),
            set: read_set(root),
        },
        user: common::read_user_state(root, offset_at),
        locked: common::read_locked(root),
        added: common::read_added(root, offset_at),
        edition: root.first_text(&["edition", "videoassettitle"]).map(Edition::from),
        source: common::read_source(root),
        original_filename: root.child_text("original_filename"),
        artwork: artwork::read(root, ArtworkKind::Poster),
        media_info: streams::read(root),
    }
}

fn read_languages(root: &Element) -> Vec<String> {
    let text = root.child_text("languages").unwrap_or_default();
    text.split([',', '/', '|']).map(str::trim).filter(|language| !language.is_empty()).map(str::to_owned).collect()
}

fn set_name(set: &Element) -> Option<String> {
    set.child_text("name").or_else(|| Some(set.text()).filter(|name| !name.is_empty()))
}

/// The domain knows one set per movie: the first with a name.
fn read_set(root: &Element) -> Option<SetReference> {
    let (set, name) = root.children_named("set").find_map(|set| Some((set, set_name(set)?)))?;
    let id = set.attribute("tmdbcolid").map(str::to_owned).or_else(|| root.child_text("collectionnumber"));
    let mut ids = Vec::new();
    ids::add(&mut ids, Provider::Tmdb, id.unwrap_or_default());
    Some(SetReference { name, plot: set.child_text("overview"), ids })
}

fn fill(root: &mut Element, nfo: &MovieNfo, existing: Option<&Element>, options: &WriteOptions) {
    let movie = &nfo.metadata;
    root.push_text("title", &movie.title);
    root.push_option("originaltitle", movie.original_title.as_deref());
    root.push_option("sorttitle", movie.sort_title.as_deref());
    root.push_value("year", movie.year);
    ratings::write(root, &movie.ratings);
    root.push_value("userrating", nfo.user.rating);
    if options.writes("top250", &[MediaServer::Kodi], existing) {
        root.push_value("top250", movie.top250);
    }
    write_sets(root, movie.set.as_ref(), existing, options);
    root.push_option("plot", movie.plot.as_deref());
    root.push_option("outline", movie.outline.as_deref());
    root.push_option("tagline", movie.tagline.as_deref());
    root.push_value("runtime", movie.runtime_minutes);
    artwork::write(root, &nfo.artwork, existing, options);
    common::write_certification(root, movie.certification.as_ref(), existing);
    write_ids(root, &movie.ids);
    root.push_all("country", &movie.countries);
    root.push_option("premiered", movie.release_date.map(values::date_text).as_deref());
    root.push_all("genre", &movie.genres);
    root.push_all("studio", &movie.studios);
    root.push_all("tag", &movie.tags);
    root.push_text("languages", &movie.spoken_languages.join(", "));
    write_people(root, movie, existing, options);
    common::write_trailers(root, &movie.trailers, options);
    common::write_watched(root, &nfo.user, options);
    common::write_added(root, nfo.added, options);
    common::write_lock(root, nfo.locked, existing, options);
    streams::write(root, nfo.media_info.as_ref(), existing);
    common::write_source(root, nfo.source, existing);
    let edition = nfo.edition.as_ref().map(Edition::as_str);
    root.push_option("edition", edition);
    root.push_option("original_filename", nfo.original_filename.as_deref());
    root.push_option("user_note", nfo.user.note.as_deref());
    if options.writes("videoassettitle", &[MediaServer::Kodi], existing) {
        root.push_option("videoassettitle", edition);
    }
}

fn write_ids(root: &mut Element, ids: &[ExternalId]) {
    root.push_option("id", ids::find(ids, &Provider::Imdb));
    root.push_option("tmdbid", ids::find(ids, &Provider::Tmdb));
    ids::write_unique_ids(root, ids);
}

fn write_people(root: &mut Element, movie: &MovieMetadata, existing: Option<&Element>, options: &WriteOptions) {
    // Emby reads the crew only after the actors; the others do not care.
    if options.writes_cast(existing) {
        people::write_cast(root, &movie.cast);
    }
    people::write_writers_and_directors(root, &movie.crew);
    people::write_other_crew(root, &movie.crew);
}

fn write_sets(root: &mut Element, set: Option<&SetReference>, existing: Option<&Element>, options: &WriteOptions) {
    let Some(set) = set.filter(|set| !set.name.trim().is_empty()) else { return };
    let tmdb = ids::find(&set.ids, &Provider::Tmdb);
    let mut element = Element::new("set");
    let has_id = existing.and_then(|root| root.child("set")).is_some_and(|set| set.attribute("tmdbcolid").is_some());
    if let Some(id) = tmdb.filter(|_| has_id || options.serves(MediaServer::Emby)) {
        element = element.with_attribute("tmdbcolid", id);
    }
    element.push_text("name", &set.name);
    element.push_option("overview", set.plot.as_deref());
    root.push(element);
    // Emby allows several sets. The first is ours, the others are only passed on.
    let sets =
        existing.into_iter().flat_map(|root| root.children_named("set")).filter_map(|set| Some((set, set_name(set)?)));
    for (other, _) in sets.skip(1).filter(|(_, name)| *name != set.name.trim()) {
        root.push(other.clone());
    }
    if options.writes("collectionnumber", &[MediaServer::Jellyfin], existing) {
        root.push_option("collectionnumber", tmdb);
    }
}
