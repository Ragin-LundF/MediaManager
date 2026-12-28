//! The NFO of a video with one or more episodes: one `<episodedetails>` root for each.

use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::Timestamp;
use mm_domain::metadata::{Certification, UserState};
use mm_domain::release::MediaSource;
use mm_domain::streams::MediaInfo;
use mm_domain::tv::{EpisodeMetadata, EpisodeNumber};

use crate::document;
use crate::error::NfoError;
use crate::fields::artwork::{self, ArtworkUrl};
use crate::fields::{common, ids, people, ratings, streams, values};
use crate::links::Subject;
use crate::options::{OffsetAt, ReadNfo, WriteOptions};
use crate::xml::{Element, write as xml};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct EpisodeNfo {
    /// In the order the show uses.
    pub number: Option<EpisodeNumber>,
    /// Where a special is shown among the regular episodes.
    pub display_number: Option<EpisodeNumber>,
    pub show_title: Option<String>,
    /// Studios and certification are those of the show.
    pub studios: Vec<String>,
    pub certification: Option<Certification>,
    pub metadata: EpisodeMetadata,
    pub user: UserState,
    /// The episode is locked as a whole.
    pub locked: bool,
    pub added: Option<Timestamp>,
    pub source: Option<MediaSource>,
    pub original_filename: Option<String>,
    /// Empty when writing keeps the links of the existing file.
    pub artwork: Vec<ArtworkUrl>,
    /// `None` when writing keeps the details of the existing file.
    pub media_info: Option<MediaInfo>,
}

const ROOT: &str = "episodedetails";

const OWN: &[&[&str]] = &[
    &[
        "title",
        "originaltitle",
        "showtitle",
        "season",
        "episode",
        "displayseason",
        "displayepisode",
        "ratings",
        "rating",
        "votes",
        "plot",
        "outline",
        "runtime",
        "premiered",
        "aired",
        "releasedate",
        "studio",
        "tag",
        "fileinfo",
        "episodenumberend",
        "source",
        "original_filename",
    ],
    common::CERTIFICATION,
    common::WATCHED,
    common::ADDED_AND_LOCK,
    artwork::OWN,
    ids::OWN,
    people::OWN,
];

/// Never empty: a file without any episode is an error.
///
/// # Errors
/// When the file is no episode NFO or exceeds the limits.
pub fn read(bytes: &[u8], offset_at: OffsetAt) -> Result<ReadNfo<Vec<EpisodeNfo>>, NfoError> {
    document::read_roots(bytes, ROOT, Subject::Episode, |root| read_root(root, offset_at))
}

/// Writes all episodes of one video. `existing` is the content of the file this one replaces.
///
/// # Errors
/// When `existing` is not blank and cannot be read as an episode NFO.
pub fn write(episodes: &[EpisodeNfo], existing: Option<&[u8]>, options: &WriteOptions) -> Result<String, NfoError> {
    let existing = document::existing_roots(existing, ROOT, Subject::Episode)?;
    let last = episodes.iter().filter_map(|episode| episode.number).max().filter(|_| episodes.len() > 1);
    let roots: Vec<Element> = episodes
        .iter()
        .map(|nfo| {
            let old = existing.iter().find(|root| read_number(root, "season", "episode") == nfo.number);
            // A file with one episode before and after describes the same one, even with a corrected number.
            let old = old.or(existing.first().filter(|_| existing.len() == 1 && episodes.len() == 1));
            document::build_root(ROOT, old, OWN, |root, old| fill(root, nfo, last, old, options))
        })
        .collect();
    Ok(xml::write(&roots))
}

fn read_number(root: &Element, season: &str, episode: &str) -> Option<EpisodeNumber> {
    let number = |name| root.child_text(name).and_then(|text| values::whole(&text));
    Some(EpisodeNumber { season: number(season)?, episode: number(episode)? })
}

fn read_root(root: &Element, offset_at: OffsetAt) -> EpisodeNfo {
    EpisodeNfo {
        number: read_number(root, "season", "episode"),
        display_number: read_number(root, "displayseason", "displayepisode"),
        show_title: root.child_text("showtitle"),
        studios: common::read_list(root, "studio"),
        certification: common::read_certification(root),
        metadata: EpisodeMetadata {
            title: root.child_text("title").unwrap_or_default(),
            original_title: root.child_text("originaltitle"),
            plot: common::read_plot(root),
            outline: root.child_text("outline"),
            first_aired: root.first_text(&["aired", "premiered", "releasedate"]).and_then(|text| values::date(&text)),
            runtime_minutes: root.child_text("runtime").and_then(|text| values::positive(&text)),
            tags: root.child_texts("tag"),
            ratings: ratings::read(root),
            ids: ids::read(root, Subject::Episode),
            cast: people::read_cast(root),
            crew: people::read_crew(root),
        },
        user: common::read_user_state(root, offset_at),
        locked: common::read_locked(root),
        added: common::read_added(root, offset_at),
        source: common::read_source(root),
        original_filename: root.child_text("original_filename"),
        artwork: artwork::read(root, ArtworkKind::Thumb),
        media_info: streams::read(root),
    }
}

fn fill(
    root: &mut Element,
    nfo: &EpisodeNfo,
    last: Option<EpisodeNumber>,
    existing: Option<&Element>,
    options: &WriteOptions,
) {
    let episode = &nfo.metadata;
    root.push_text("title", &episode.title);
    root.push_option("originaltitle", episode.original_title.as_deref());
    root.push_option("showtitle", nfo.show_title.as_deref());
    root.push_value("season", nfo.number.map(|number| number.season));
    root.push_value("episode", nfo.number.map(|number| number.episode));
    root.push_value("displayseason", nfo.display_number.map(|number| number.season));
    root.push_value("displayepisode", nfo.display_number.map(|number| number.episode));
    super::write_main_id(root, &episode.ids);
    ids::write_unique_ids(root, &episode.ids);
    ratings::write(root, &episode.ratings);
    root.push_value("userrating", nfo.user.rating);
    root.push_option("plot", episode.plot.as_deref());
    root.push_option("outline", episode.outline.as_deref());
    root.push_value("runtime", episode.runtime_minutes);
    artwork::write(root, &nfo.artwork, existing, options);
    common::write_certification(root, nfo.certification.as_ref());
    let first_aired = episode.first_aired.map(values::date_text);
    root.push_option("premiered", first_aired.as_deref());
    root.push_option("aired", first_aired.as_deref());
    common::write_watched(root, &nfo.user, options);
    root.push_all("studio", &nfo.studios);
    root.push_all("tag", &episode.tags);
    // Emby reads the crew only after the actors; the others do not care.
    if options.writes_cast() {
        people::write_cast(root, &episode.cast);
    }
    people::write_writers_and_directors(root, &episode.crew);
    people::write_other_crew(root, &episode.crew);
    common::write_added(root, nfo.added, options);
    common::write_lock(root, nfo.locked, options);
    streams::write(root, nfo.media_info.as_ref(), existing);
    if options.serves_emby_or_jellyfin() {
        root.push_value("episodenumberend", last.map(|number| number.episode));
    }
    common::write_source(root, nfo.source, existing);
    root.push_option("original_filename", nfo.original_filename.as_deref());
    root.push_option("user_note", nfo.user.note.as_deref());
}
