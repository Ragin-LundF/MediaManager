use std::collections::{BTreeSet, HashMap, HashSet};

use mm_domain::ids::{EpisodeId, LibraryId, RootId, ShowId, Timestamp};
use mm_domain::release::Resolution;
use mm_domain::rows::{AttentionFlag, EpisodeRow, Home, MissingLanguages, ShowRow};
use mm_domain::tv::{EpisodeNumbers, EpisodeOrder};
use rusqlite::{Connection, OptionalExtension, Row};

use super::files::{FileSummary, summarize};
use super::flags;
use crate::files::{VIDEO, gone_shows};
use crate::sql::{json, path};
use crate::{Result, Store};

impl Store {
    /// The shows of one library, or of all, in no particular order.
    pub fn show_rows(&self, library: Option<LibraryId>) -> Result<Vec<ShowRow>> {
        self.read(|tx| {
            let library = library.map(|id| id.0);
            let source = "shows s JOIN media_files f ON f.show_id = s.id WHERE (?1 IS NULL OR s.library_id = ?1)";
            let mut files = summarize(tx, "s.id", source, "1", [library])?;
            let mut episodes = count_episodes(tx, library)?;
            let gone = gone_shows(tx)?;
            let mut statement = tx.prepare_cached(
                "SELECT s.id, s.library_id, s.title, s.original_title, s.sort_title, s.year, s.genres, s.tags,
                        s.certification, s.rating, s.status, s.added, s.identified, s.needs_review, s.hidden,
                        s.root_id, s.folder, r.offline
                 FROM shows s JOIN library_roots r ON r.id = s.root_id
                 WHERE ?1 IS NULL OR s.library_id = ?1",
            )?;
            let shows = statement.query_map([library], |row| {
                let id = row.get("id")?;
                show_row(row, &files.remove(&id).unwrap_or_default(), &episodes.remove(&id).unwrap_or_default(), &gone)
            })?;
            Ok(shows.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// The episodes of a show by number; those without a number come last.
    pub fn episode_rows(&self, show: ShowId) -> Result<Vec<EpisodeRow>> {
        self.read(|tx| {
            let Some((order, offline)) = tx
                .prepare_cached(
                    "SELECT s.episode_order, r.offline FROM shows s JOIN library_roots r ON r.id = s.root_id
                     WHERE s.id = ?1",
                )?
                .query_row([show.0], |row| Ok((json(row, "episode_order")?, row.get("offline")?)))
                .optional()?
            else {
                return Ok(Vec::new());
            };
            let source = "episodes e JOIN episode_files l ON l.episode_id = e.id
                          JOIN media_files f ON f.id = l.file_id WHERE e.show_id = ?1";
            let mut files = summarize(tx, "e.id", source, "1", [show.0])?;
            let mut statement = tx.prepare_cached(
                "SELECT id, numbers, title, json_quote(first_aired) AS first_aired, watched, not_collecting,
                        identified,
                        EXISTS (SELECT 1 FROM episode_files WHERE episode_id = episodes.id) AS has_files
                 FROM episodes WHERE show_id = ?1",
            )?;
            let mut episodes = statement
                .query_map([show.0], |row| {
                    let files = files.remove(&row.get("id")?).unwrap_or_default();
                    episode_row(row, show, order, offline, files)
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            episodes.sort_by_key(|episode| (episode.number.is_none(), episode.number, episode.id));
            Ok(episodes)
        })
    }
}

#[derive(Default)]
struct EpisodeCounts {
    seasons: HashSet<u32>,
    with_video: u32,
    watched: u32,
    missing: u32,
    without_number: bool,
    resolutions: BTreeSet<Resolution>,
}

fn count_episodes(tx: &Connection, library: Option<i64>) -> Result<HashMap<i64, EpisodeCounts>> {
    let mut with_video: HashMap<i64, Vec<Resolution>> = HashMap::new();
    let mut statement = tx.prepare_cached(
        "SELECT l.episode_id, f.width, f.height FROM media_files f JOIN episode_files l ON l.file_id = f.id
             WHERE f.role = ?1 AND f.missing = 0",
    )?;
    let mut rows = statement.query([VIDEO])?;
    while let Some(row) = rows.next()? {
        let size = row.get::<_, Option<u32>>("width")?.zip(row.get("height")?);
        let resolution = size.map(|(width, height)| Resolution::from_dimensions(width, height));
        with_video.entry(row.get("episode_id")?).or_default().extend(resolution);
    }
    let mut statement = tx.prepare_cached(
        "SELECT e.show_id, s.episode_order, e.id, e.numbers, e.watched, e.not_collecting,
                e.first_aired <= date('now') AS aired
         FROM shows s JOIN episodes e ON e.show_id = s.id
         WHERE ?1 IS NULL OR s.library_id = ?1",
    )?;
    let mut rows = statement.query([library])?;
    let mut counts: HashMap<i64, EpisodeCounts> = HashMap::new();
    while let Some(row) = rows.next()? {
        let number = json::<EpisodeNumbers>(row, "numbers")?.in_order(json(row, "episode_order")?);
        let season = number.map(|number| number.season);
        let show = counts.entry(row.get("show_id")?).or_default();
        if let Some(resolutions) = with_video.get(&row.get("id")?) {
            show.resolutions.extend(resolutions);
            show.with_video += 1;
            show.watched += u32::from(row.get::<_, bool>("watched")?);
            show.without_number |= season.is_none();
            show.seasons.extend(season.filter(|season| *season > 0));
        } else if season != Some(0)
            && !row.get::<_, bool>("not_collecting")?
            && row.get::<_, Option<bool>>("aired")? == Some(true)
        {
            show.missing += 1;
        }
    }
    Ok(counts)
}

fn show_row(
    row: &Row<'_>,
    files: &FileSummary,
    episodes: &EpisodeCounts,
    gone: &HashSet<ShowId>,
) -> rusqlite::Result<ShowRow> {
    let hidden = row.get("hidden")?;
    let home = Home { root: RootId(row.get("root_id")?), folder: path(row, "folder")?, is_shared: false };
    let id = ShowId(row.get("id")?);
    let gone = gone.contains(&id);
    let mut attention = flags([
        (AttentionFlag::Unidentified, !row.get::<_, bool>("identified")?),
        (AttentionFlag::NeedsReview, row.get("needs_review")?),
        (AttentionFlag::MissingNfo, !files.has_nfo),
        (AttentionFlag::MissingPoster, files.poster.is_none()),
        (AttentionFlag::MissingFanart, !files.has_fanart),
        (AttentionFlag::MissingEpisodes, episodes.missing > 0),
        (AttentionFlag::MissingNumber, episodes.without_number),
        (AttentionFlag::MissingVideo, episodes.with_video == 0 || row.get("offline")?),
    ]);
    super::calm(&mut attention, hidden, gone);
    Ok(ShowRow {
        id,
        library_id: LibraryId(row.get("library_id")?),
        title: row.get("title")?,
        original_title: row.get("original_title")?,
        sort_title: row.get("sort_title")?,
        year: row.get("year")?,
        poster: files.poster,
        genres: json(row, "genres")?,
        tags: json(row, "tags")?,
        certification: row.get("certification")?,
        rating: row.get("rating")?,
        status: json(row, "status")?,
        season_count: u32::try_from(episodes.seasons.len()).unwrap_or(u32::MAX),
        episode_count: episodes.with_video,
        watched_count: episodes.watched,
        missing_count: episodes.missing,
        resolutions: episodes.resolutions.iter().copied().collect(),
        missing_languages: MissingLanguages::default(),
        folder_name: super::name_of(&home.folder),
        home,
        name_differs: false,
        added: Timestamp(row.get("added")?),
        hidden,
        gone,
        attention,
    })
}

/// An episode the library never had gets no flags of its own; it counts for its show.
fn episode_row(
    row: &Row<'_>,
    show: ShowId,
    order: EpisodeOrder,
    offline: bool,
    files: FileSummary,
) -> rusqlite::Result<EpisodeRow> {
    let number = json::<EpisodeNumbers>(row, "numbers")?.in_order(order);
    let attention = if row.get("has_files")? {
        flags([
            (AttentionFlag::Unidentified, !row.get::<_, bool>("identified")?),
            (AttentionFlag::MissingNfo, !files.has_nfo),
            (AttentionFlag::MissingNumber, number.is_none()),
            (AttentionFlag::MissingVideo, !files.has_video || offline),
        ])
    } else {
        Vec::new()
    };
    Ok(EpisodeRow {
        id: EpisodeId(row.get("id")?),
        show_id: show,
        number,
        title: row.get("title")?,
        first_aired: json(row, "first_aired")?,
        thumb: files.thumb,
        resolution: files.resolution,
        hdr: files.hdr,
        video: files.video,
        watched: row.get("watched")?,
        not_collecting: row.get("not_collecting")?,
        name_differs: false,
        attention,
    })
}
