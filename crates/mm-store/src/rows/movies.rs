use mm_domain::ids::{LibraryId, MovieId, MovieSetId, Timestamp};
use mm_domain::rows::{AttentionFlag, MovieRow};
use rusqlite::Row;

use super::files::{FileSummary, summarize};
use super::flags;
use crate::sql::json;
use crate::{Result, Store};

impl Store {
    /// The movies of one library, or of all, in no particular order.
    pub fn movie_rows(&self, library: Option<LibraryId>) -> Result<Vec<MovieRow>> {
        self.read(|tx| {
            let library = library.map(|id| id.0);
            let source = "movies m JOIN media_files f ON f.movie_id = m.id WHERE (?1 IS NULL OR m.library_id = ?1)";
            let mut files = summarize(tx, "m.id", source, [library])?;
            let mut statement = tx.prepare_cached(
                "SELECT m.id, m.library_id, m.set_id, m.title, m.original_title, m.sort_title, m.year, m.genres, m.tags,
                        m.certification, m.rating, m.runtime_minutes, m.edition, m.source, m.watched, m.added,
                        m.identified, m.needs_review, r.offline
                 FROM movies m JOIN library_roots r ON r.id = m.root_id
                 WHERE ?1 IS NULL OR m.library_id = ?1",
            )?;
            let movies = statement.query_map([library], |row| {
                let files = files.remove(&row.get("id")?).unwrap_or_default();
                movie_row(row, files)
            })?;
            Ok(movies.collect::<rusqlite::Result<_>>()?)
        })
    }
}

fn movie_row(row: &Row<'_>, files: FileSummary) -> rusqlite::Result<MovieRow> {
    let attention = flags([
        (AttentionFlag::Unidentified, !row.get::<_, bool>("identified")?),
        (AttentionFlag::NeedsReview, row.get("needs_review")?),
        (AttentionFlag::MissingNfo, !files.has_nfo),
        (AttentionFlag::MissingPoster, files.poster.is_none()),
        (AttentionFlag::MissingFanart, !files.has_fanart),
        (AttentionFlag::MissingVideo, !files.has_video || row.get("offline")?),
    ]);
    Ok(MovieRow {
        id: MovieId(row.get("id")?),
        library_id: LibraryId(row.get("library_id")?),
        set_id: row.get::<_, Option<i64>>("set_id")?.map(MovieSetId),
        title: row.get("title")?,
        original_title: row.get("original_title")?,
        sort_title: row.get("sort_title")?,
        year: row.get("year")?,
        poster: files.poster,
        genres: json(row, "genres")?,
        tags: json(row, "tags")?,
        certification: row.get("certification")?,
        rating: row.get("rating")?,
        runtime_minutes: row.get("runtime_minutes")?,
        edition: json(row, "edition")?,
        source: json(row, "source")?,
        resolution: files.resolution,
        hdr: files.hdr,
        video_codec: files.video_codec,
        audio_languages: files.audio_languages,
        size: files.video_size,
        watched: row.get("watched")?,
        added: Timestamp(row.get("added")?),
        attention,
    })
}
