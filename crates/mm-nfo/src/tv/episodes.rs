//! The NFO of a video with one or more episodes: one `<episodedetails>` root for each.

use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::Timestamp;
use mm_domain::metadata::{Certification, ExternalId, UserState};
use mm_domain::release::MediaSource;
use mm_domain::streams::MediaInfo;
use mm_domain::tv::{EpisodeMetadata, EpisodeNumber};

use crate::document;
use crate::error::NfoError;
use crate::fields::artwork::{self, ArtworkUrl};
use crate::fields::{common, ids, people, ratings, streams, values};
use crate::links::Subject;
use crate::options::{EMBY_AND_JELLYFIN, OffsetAt, ReadNfo, WriteOptions};
use crate::xml::{Element, write as xml};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct EpisodeNfo {
    /// In the order the show uses.
    pub number: Option<EpisodeNumber>,
    /// The number the existing file has for it, if it was another one. Reading gives none.
    pub former_number: Option<EpisodeNumber>,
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

/// Writes the episodes of one video. `existing` is the content of the file this one replaces; the blocks of its other
/// episodes stay, except for those with a number in `former`: the video no longer holds them.
///
/// # Errors
/// When `existing` is not blank and cannot be read as an episode NFO.
pub fn write(
    episodes: &[EpisodeNfo],
    former: &[EpisodeNumber],
    existing: Option<&[u8]>,
    options: &WriteOptions,
) -> Result<String, NfoError> {
    let existing = document::existing_roots(existing, ROOT, Subject::Episode)?;
    let blocks: Vec<Block> =
        existing.iter().map(|root| Block { number: number_of(root), ids: ids::read(root, Subject::Episode) }).collect();
    let same = blocks_of(episodes, &blocks);
    let mut old: Vec<Option<&Element>> = same.iter().map(|same| same.map(|index| &existing[index])).collect();
    let others = existing.iter().enumerate().filter(|(index, _)| !same.contains(&Some(*index)));
    let mut others: Vec<&Element> = others.map(|(_, root)| root).collect();
    if existing.len() == episodes.len() || others.len() == existing.len() {
        // As many episodes as before are the same ones, some with a corrected number. And when no number fits, the
        // blocks are not about further episodes of this video.
        let rest = std::mem::take(&mut others);
        if existing.len() == episodes.len() {
            old.iter_mut().filter(|old| old.is_none()).zip(rest).for_each(|(old, root)| *old = Some(root));
        }
    }

    others.retain(|root| number_of(root).is_none_or(|number| !former.contains(&number)));

    let numbers = episodes.iter().map(|nfo| nfo.number).chain(others.iter().map(|root| number_of(root)));
    let last = numbers.flatten().max().filter(|_| episodes.len() + others.len() > 1);
    let mut roots: Vec<(Option<EpisodeNumber>, Element)> = Vec::new();
    for (nfo, old) in episodes.iter().zip(old) {
        let root = document::build_root(ROOT, old, OWN, |root, old| fill(root, nfo, last, old, options));
        roots.push((nfo.number, root));
    }
    if !others.is_empty() {
        roots.extend(others.into_iter().map(|root| (number_of(root), root.clone())));
        roots.sort_by_key(|(number, _)| *number);
    }
    let roots: Vec<Element> = roots.into_iter().map(|(_, root)| root).collect();
    Ok(xml::write(&roots))
}

/// What tells which episode a part of an existing file is about.
#[derive(Debug, Clone)]
pub struct Block {
    pub number: Option<EpisodeNumber>,
    pub ids: Vec<ExternalId>,
}

/// The position of the block about each episode: the one with its id, else with its old number, else with its number.
/// After a change of numbers, the last one alone would give an episode what belongs to another.
#[must_use]
pub fn blocks_of(episodes: &[EpisodeNfo], blocks: &[Block]) -> Vec<Option<usize>> {
    let mut found: Vec<Option<usize>> = vec![None; episodes.len()];
    let is_same = |rule: u8, nfo: &EpisodeNfo, block: &Block| match rule {
        0 => block.ids.iter().any(|id| nfo.metadata.ids.contains(id)),
        1 => nfo.former_number.is_some() && nfo.former_number == block.number,
        _ => nfo.number == block.number,
    };
    for rule in 0..3 {
        for (index, nfo) in episodes.iter().enumerate() {
            if found[index].is_none() {
                let mut free = (0..blocks.len()).filter(|block| !found.contains(&Some(*block)));
                found[index] = free.find(|block| is_same(rule, nfo, &blocks[*block]));
            }
        }
    }
    found
}

fn number_of(root: &Element) -> Option<EpisodeNumber> {
    read_number(root, "season", "episode")
}

fn read_number(root: &Element, season: &str, episode: &str) -> Option<EpisodeNumber> {
    let number = |name| root.child_text(name).and_then(|text| values::whole(&text));
    Some(EpisodeNumber { season: number(season)?, episode: number(episode)? })
}

fn read_root(root: &Element, offset_at: OffsetAt) -> EpisodeNfo {
    EpisodeNfo {
        number: number_of(root),
        former_number: None,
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
    common::write_certification(root, nfo.certification.as_ref(), existing);
    let first_aired = episode.first_aired.map(values::date_text);
    root.push_option("premiered", first_aired.as_deref());
    root.push_option("aired", first_aired.as_deref());
    common::write_watched(root, &nfo.user, options);
    root.push_all("studio", &nfo.studios);
    root.push_all("tag", &episode.tags);
    // Emby reads the crew only after the actors; the others do not care.
    if options.writes_cast(existing) {
        people::write_cast(root, &episode.cast);
    }
    people::write_writers_and_directors(root, &episode.crew);
    people::write_other_crew(root, &episode.crew);
    common::write_added(root, nfo.added, options);
    common::write_lock(root, nfo.locked, existing, options);
    streams::write(root, nfo.media_info.as_ref(), existing);
    if options.writes("episodenumberend", EMBY_AND_JELLYFIN, existing) {
        root.push_value("episodenumberend", last.map(|number| number.episode));
    }
    common::write_source(root, nfo.source, existing);
    root.push_option("original_filename", nfo.original_filename.as_deref());
    root.push_option("user_note", nfo.user.note.as_deref());
}
