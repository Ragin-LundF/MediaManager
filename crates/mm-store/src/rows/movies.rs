use std::collections::HashSet;
use std::path::Path;

use mm_domain::ids::{LibraryId, MovieId, MovieSetId, RootId, Timestamp};
use mm_domain::movies::MovieLayout;
use mm_domain::rows::{AttentionFlag, Home, MissingLanguages, MovieRow};
use rusqlite::Row;

use super::files::{FileSummary, summarize};
use super::flags;
use crate::files::gone_movies;
use crate::sql::{json, path};
use crate::{Result, Store};

impl Store {
    /// The movies of one library, or of all, in no particular order.
    pub fn movie_rows(&self, library: Option<LibraryId>) -> Result<Vec<MovieRow>> {
        self.read(|tx| {
            let library = library.map(|id| id.0);
            let source = "movies m JOIN media_files f ON f.movie_id = m.id WHERE (?1 IS NULL OR m.library_id = ?1)";
            // Of a movie directly in the root, only what is there itself.
            let is_home = "CASE m.folder WHEN '' THEN instr(f.path, '/') = 0
                           ELSE substr(f.path, 1, length(m.folder) + 1) = m.folder || '/' END";
            let mut files = summarize(tx, "m.id", source, is_home, [library])?;
            let gone = gone_movies(tx)?;
            let mut statement = tx.prepare_cached(
                "SELECT m.id, m.library_id, m.set_id, m.title, m.original_title, m.sort_title, m.year, m.genres, m.tags,
                        m.certification, m.rating, m.runtime_minutes, m.edition, m.source, m.watched, m.added,
                        m.identified, m.needs_review, m.hidden, m.root_id, m.folder, m.layout, r.offline
                 FROM movies m JOIN library_roots r ON r.id = m.root_id
                 WHERE ?1 IS NULL OR m.library_id = ?1",
            )?;
            let movies = statement.query_map([library], |row| {
                let files = files.remove(&row.get("id")?).unwrap_or_default();
                movie_row(row, files, &gone)
            })?;
            Ok(movies.collect::<rusqlite::Result<_>>()?)
        })
    }
}

fn movie_row(row: &Row<'_>, files: FileSummary, gone: &HashSet<MovieId>) -> rusqlite::Result<MovieRow> {
    let hidden = row.get("hidden")?;
    let home = Home {
        root: RootId(row.get("root_id")?),
        folder: path(row, "folder")?,
        is_shared: json::<MovieLayout>(row, "layout")? == MovieLayout::SharedFolder,
    };
    let id = MovieId(row.get("id")?);
    let gone = gone.contains(&id);
    let mut attention = flags([
        (AttentionFlag::Unidentified, !row.get::<_, bool>("identified")?),
        (AttentionFlag::NeedsReview, row.get("needs_review")?),
        (AttentionFlag::MissingNfo, !files.has_nfo),
        (AttentionFlag::MissingPoster, files.poster.is_none()),
        (AttentionFlag::MissingFanart, !files.has_fanart),
        (AttentionFlag::MissingVideo, !files.has_video || row.get("offline")?),
    ]);
    super::calm(&mut attention, hidden, gone);
    Ok(MovieRow {
        id,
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
        missing_languages: MissingLanguages::default(),
        file_name: file_name(files.video_path.as_deref(), &home.folder),
        home,
        name_differs: false,
        size: files.video_size,
        watched: row.get("watched")?,
        added: Timestamp(row.get("added")?),
        hidden,
        gone,
        attention,
    })
}

/// The files of a disc have the same names on every disc.
fn file_name(video: Option<&Path>, folder: &Path) -> String {
    let is_disc = |name: &str| {
        ["video_ts", "bdmv", "hvdvd_ts", "video_ts.ifo", "index.bdmv"]
            .iter()
            .any(|disc| name.eq_ignore_ascii_case(disc))
    };
    let mut name = video.map_or_default(super::name_of);
    if name.is_empty() || is_disc(&name) {
        let own = video.and_then(Path::parent).map(super::name_of);
        name = own.filter(|name| !name.is_empty()).unwrap_or_else(|| super::name_of(folder));
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disc_is_called_like_its_folder() {
        let name = |video: &str| file_name(Some(Path::new(video)), Path::new("Movies/Heat (1995)"));
        assert_eq!(name("Movies/Heat (1995)/heat.mkv"), "heat.mkv");
        assert_eq!(name("Movies/Heat (1995)/VIDEO_TS"), "Heat (1995)");
        assert_eq!(name("Movies/Heat (1995)/index.bdmv"), "Heat (1995)");
        assert_eq!(file_name(None, Path::new("Movies/Heat (1995)")), "Heat (1995)");
    }
}
