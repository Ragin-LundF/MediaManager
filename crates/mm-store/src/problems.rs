//! Videos that may be damaged.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use mm_domain::files::FileProblem;
use mm_domain::ids::{EpisodeId, ItemRef, LibraryId, MediaFileId, MovieId, ShowId, Timestamp};
use rusqlite::{Row, params};

use crate::files::VIDEO;
use crate::sql::{Json, json, path, size, size_to_sql};
use crate::{Result, Store};

/// Below this share of its runtime a video is short, in percent. PAL and television cuts stay well above it.
const SHORT: u32 = 60;
/// Runtimes are whole minutes, which says too little about a very short film.
const LEAST_MINUTES: u32 = 10;

/// A video with something that can mean a damage. What its name says about it is up to the caller.
#[derive(Debug, Clone, PartialEq)]
pub struct Suspect {
    pub file: MediaFileId,
    /// A movie or an episode. A file with several episodes is there once for each.
    pub item: ItemRef,
    /// Relative to its root.
    pub path: PathBuf,
    pub size: u64,
    pub version: Option<String>,
    /// What was found out by reading the file.
    pub stored: Option<FileProblem>,
    /// `ffprobe` has read it and found no picture.
    pub has_no_video: bool,
    pub runtime: Runtime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runtime {
    Fits,
    Short,
    /// The file or the runtime is unknown, or they cannot be compared.
    Unknown,
}

impl Runtime {
    fn of(seconds: Option<u32>, minutes: Option<u32>) -> Self {
        match (seconds, minutes) {
            // 60 seconds of a minute and 100 percent
            (Some(seconds), Some(minutes)) if minutes >= LEAST_MINUTES => {
                let is_short = u64::from(seconds) * 100 < u64::from(minutes) * 60 * u64::from(SHORT);
                if is_short { Self::Short } else { Self::Fits }
            }
            _ => Self::Unknown,
        }
    }
}

impl Suspect {
    fn read(row: &Row<'_>, item: ItemRef, runtime: Runtime) -> rusqlite::Result<Self> {
        Ok(Self {
            file: MediaFileId(row.get("id")?),
            item,
            path: path(row, "path")?,
            size: size(row, "size")?,
            version: row.get("version")?,
            stored: json(row, "problem")?,
            has_no_video: row.get("has_no_video")?,
            runtime,
        })
    }

    fn is_one(&self) -> bool {
        self.size == 0 || self.stored.is_some() || self.has_no_video || self.runtime == Runtime::Short
    }
}

impl Store {
    /// Of the movies of a library or of all, or of one movie. A part of a film and a cut with a name of its own have no
    /// known runtime.
    pub fn suspicious_movies(&self, library: Option<LibraryId>, movie: Option<MovieId>) -> Result<Vec<Suspect>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached(
                "SELECT m.id AS movie_id, f.id, f.path, f.size, f.version, f.problem,
                        f.info IS NOT NULL AND f.width IS NULL AS has_no_video,
                        CASE WHEN f.part IS NULL AND m.edition IS NULL THEN f.info ->> '$.duration_secs' END AS duration,
                        m.runtime_minutes AS runtime
                 FROM movies m JOIN media_files f ON f.movie_id = m.id
                 WHERE f.role = ?1 AND NOT f.missing AND (?2 IS NULL OR m.library_id = ?2)
                       AND (?3 IS NULL OR m.id = ?3)",
            )?;
            let mut rows = statement.query(params![VIDEO, library.map(|id| id.0), movie.map(|id| id.0)])?;
            let mut suspects = Vec::new();
            while let Some(row) = rows.next()? {
                let runtime = Runtime::of(row.get("duration")?, row.get("runtime")?);
                let suspect = Suspect::read(row, ItemRef::Movie(MovieId(row.get("movie_id")?)), runtime)?;
                suspects.extend(Some(suspect).filter(Suspect::is_one));
            }
            Ok(suspects)
        })
    }

    /// Of the episodes of a library or of all, or of one show, each with its show.
    ///
    /// Many sources give all episodes the runtime of the series, or that of its slot on television. So an episode is only
    /// short when the episodes of its show have different runtimes and more of the files fit theirs than not. Specials,
    /// parts and files with several episodes are never short.
    pub fn suspicious_episodes(
        &self,
        library: Option<LibraryId>,
        show: Option<ShowId>,
    ) -> Result<Vec<(ShowId, Suspect)>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached(
                "SELECT e.show_id, e.id AS episode_id, f.id, f.path, f.size, f.version, f.problem,
                        f.info IS NOT NULL AND f.width IS NULL AS has_no_video,
                        CASE WHEN f.part IS NULL AND (e.numbers ->> '$.aired.season') IS NOT 0
                             THEN f.info ->> '$.duration_secs' END AS duration,
                        e.metadata ->> '$.runtime_minutes' AS runtime
                 FROM shows s CROSS JOIN episodes e ON e.show_id = s.id
                      CROSS JOIN episode_files l ON l.episode_id = e.id CROSS JOIN media_files f ON f.id = l.file_id
                 WHERE f.role = ?1 AND NOT f.missing AND (?2 IS NULL OR s.library_id = ?2)
                       AND (?3 IS NULL OR s.id = ?3)",
            )?;
            let mut rows = statement.query(params![VIDEO, library.map(|id| id.0), show.map(|id| id.0)])?;
            let mut shows: HashMap<i64, ShowFiles> = HashMap::new();
            while let Some(row) = rows.next()? {
                let minutes: Option<u32> = row.get("runtime")?;
                let runtime = Runtime::of(row.get("duration")?, minutes);
                let files = shows.entry(row.get("show_id")?).or_default();
                files.runtimes.extend(minutes);
                let id = MediaFileId(row.get("id")?);
                *files.episodes_in.entry(id).or_default() += 1;
                match runtime {
                    Runtime::Fits => files.fitting += 1,
                    Runtime::Short => files.short += 1,
                    Runtime::Unknown => {}
                }
                let suspect = Suspect::read(row, ItemRef::Episode(EpisodeId(row.get("episode_id")?)), runtime)?;
                files.suspects.extend(Some(suspect).filter(Suspect::is_one));
            }
            Ok(shows
                .into_iter()
                .flat_map(|(show, files)| files.judged().map(move |file| (ShowId(show), file)))
                .collect())
        })
    }

    /// Remembers what reading a video said about it, unless the library knows by now that the file has changed.
    /// `None` takes back that its end is missing; a file that cannot be read stays one until `ffprobe` reads it. That
    /// success would hide a missing end, so a missing end is kept above all.
    pub fn set_video_problem(
        &self,
        file: MediaFileId,
        (size, modified): (u64, Timestamp),
        problem: Option<FileProblem>,
    ) -> Result<bool> {
        self.write(|tx| {
            let mut statement = tx.prepare_cached(
                "UPDATE media_files SET problem = ?1
                 WHERE id = ?2 AND size = ?3 AND modified = ?4 AND problem IS NOT ?1
                       AND (problem IS NULL OR ?1 = ?5 OR ?1 IS NULL AND problem = ?5)",
            )?;
            let changed = statement.execute(params![
                problem.map(Json),
                file.0,
                size_to_sql(size),
                modified.0,
                Json(FileProblem::EndsEarly)
            ])?;
            Ok(changed > 0)
        })
    }
}

/// The videos of a show, and whether its runtimes say something about them.
#[derive(Default)]
struct ShowFiles {
    suspects: Vec<Suspect>,
    runtimes: HashSet<u32>,
    episodes_in: HashMap<MediaFileId, u32>,
    fitting: u32,
    short: u32,
}

impl ShowFiles {
    fn judged(self) -> impl Iterator<Item = Suspect> {
        let is_reliable = self.runtimes.len() > 1 && self.fitting > self.short;
        let suspects = self.suspects.into_iter().map(move |mut suspect| {
            if !is_reliable || self.episodes_in[&suspect.file] > 1 {
                suspect.runtime = Runtime::Unknown;
            }
            suspect
        });
        suspects.filter(Suspect::is_one)
    }
}
